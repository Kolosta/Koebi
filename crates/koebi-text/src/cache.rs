//! Lines laid out once and reused while their text and style stay the same.
//!
//! An interface draws the same labels frame after frame: shaping them again each time (fonts
//! for each character, `cmap`, kerning and ligature lookups) was most of a frame. A
//! [`LineCache`] keeps each line laid out under its text and style; a frame looks it up with a
//! hash and one comparison of the text, and only text never seen, or not seen for a while, is
//! shaped.
//!
//! A line given a room to fit is kept by where it is cut, not by the room: a label that fits is
//! the same line at every width, and a label being resized is laid out again only when its cut
//! moves, never on each pixel of the drag. Each line remembers where its last [`ROOMS`] rooms
//! cut it, so a steady frame measures nothing. A drag that moves a cut lays that cut out once,
//! which allocates (its text and glyphs); between cuts it allocates nothing.
//!
//! Lines unused for [`KEEP_FRAMES`] frames are dropped at the end of a frame, and the cache never
//! holds more than [`MAX_LINES`]: memory stays bounded however much text goes by (a counter, a
//! field being typed in). A steady frame allocates nothing.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use crate::fonts::{FontId, Fonts};
use crate::line::{Cut, TextLine, TextStyle};

/// Frames a line stays cached without being used.
pub const KEEP_FRAMES: u64 = 120;
/// Most lines cached at once.
pub const MAX_LINES: usize = 8192;
/// Rooms each line remembers with where they cut it: one title drawn at a few widths in a frame
/// (in several areas) finds its cuts without measuring again.
pub const ROOMS: usize = 4;

/// What a line was laid out from, but its text: the text's hash stands for it, its bytes are
/// compared on a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    text: u64,
    font: FontId,
    size: u32,
    tracking: u32,
    kerning: bool,
    ligatures: bool,
    /// Where the line is cut to fit its room, `None` for the whole line.
    cut: Option<Cut>,
}

impl Key {
    /// The key of the whole line.
    fn new(text: &str, style: &TextStyle) -> Self {
        Self {
            text: hash_text(text),
            font: style.font,
            size: style.size.to_bits(),
            tracking: style.tracking.to_bits(),
            kerning: style.features.kerning,
            ligatures: style.features.ligatures,
            cut: None,
        }
    }
}

/// FNV-1a over the text's bytes: fast on short strings, enough to tell labels apart (a match
/// still compares the text).
fn hash_text(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// A hasher for keys already made of a hash: it mixes the fields as they come, without the
/// cost of `SipHash`'s protection against chosen keys (the keys are the interface's own text).
#[derive(Clone, Copy, Debug, Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }

    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        // The multiply-rotate step of FxHash.
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

#[derive(Clone, Debug)]
struct Entry {
    text: Box<str>,
    line: TextLine,
    used: u64,
    /// The last rooms asked of this whole line, by their bits, and where each cuts it, newest
    /// first; forgotten when the line is laid out again.
    rooms: [Option<(u32, Option<Cut>)>; ROOMS],
}

impl Entry {
    /// Where `room` cuts this whole line: remembered, or measured and remembered.
    fn cut(&mut self, fonts: &Fonts, text: &str, style: &TextStyle, room: f32) -> Option<Cut> {
        let bits = room.to_bits();
        if let Some(&(_, cut)) = self.rooms.iter().flatten().find(|(kept, _)| *kept == bits) {
            return cut;
        }
        let cut = self.line.cut(fonts, text, style, room);
        self.rooms.rotate_right(1);
        self.rooms[0] = Some((bits, cut));
        cut
    }
}

/// Lines laid out from their text and style, kept while they are used ([module](self)).
#[derive(Clone, Debug, Default)]
pub struct LineCache {
    lines: HashMap<Key, Entry, BuildHasherDefault<KeyHasher>>,
    frame: u64,
    /// Kept for [`Self::end_frame`]: the keys to drop, without allocating each frame.
    stale: Vec<Key>,
}

impl LineCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// `text` laid out in `style` on one line, cut with an ellipsis to `max_width` when given
    /// ([`TextLine::layout_truncated`]): from the cache, or laid out and kept. A line that fits
    /// is the whole line, whatever `max_width`; a cut one is kept by its cut ([module](self)).
    #[allow(
        clippy::missing_panics_doc,
        reason = "the whole line's entry is looked up or made just before it is read back"
    )]
    pub fn line(
        &mut self,
        fonts: &Fonts,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> &TextLine {
        let whole = Key::new(text, style);
        let Some(room) = max_width else {
            return self.entry(fonts, text, style, whole);
        };
        let Some(cut) = self
            .slot(fonts, text, style, whole)
            .cut(fonts, text, style, room)
        else {
            // The whole line fits: it was just looked up, its text compared.
            return &self
                .lines
                .get(&whole)
                .expect("the whole line was just cached")
                .line;
        };
        self.entry(
            fonts,
            text,
            style,
            Key {
                cut: Some(cut),
                ..whole
            },
        )
    }

    /// The line of `key`, laid out first when it is not cached ([`Self::slot`]).
    fn entry(&mut self, fonts: &Fonts, text: &str, style: &TextStyle, key: Key) -> &TextLine {
        &self.slot(fonts, text, style, key).line
    }

    /// The entry of `key`, its line laid out first when it is not cached: the whole line, then
    /// cut where the key says.
    fn slot(&mut self, fonts: &Fonts, text: &str, style: &TextStyle, key: Key) -> &mut Entry {
        let frame = self.frame;
        let hit = matches!(self.lines.get(&key), Some(entry) if &*entry.text == text);
        if !hit && !self.lines.contains_key(&key) && self.lines.len() >= MAX_LINES {
            self.evict_oldest();
        }
        let entry = self.lines.entry(key).or_insert_with(|| Entry {
            text: Box::from(""),
            line: TextLine::new(),
            used: frame,
            rooms: [None; ROOMS],
        });
        if !hit {
            // A new line, or a hash collision replacing the other text: rare, it only costs a
            // layout.
            entry.text = text.into();
            entry.rooms = [None; ROOMS];
            entry.line.layout(fonts, text, style);
            if let Some(cut) = key.cut {
                entry.line.apply_cut(fonts, style, cut);
            }
        }
        entry.used = frame;
        entry
    }

    /// Ends a frame: lines unused for [`KEEP_FRAMES`] frames go.
    pub fn end_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        // Every frame, a look at each line would cost as much as the lookups; once a while is
        // enough.
        if !frame.is_multiple_of(32) {
            return;
        }
        self.stale.clear();
        self.stale.extend(
            self.lines
                .iter()
                .filter(|(_, entry)| frame - entry.used > KEEP_FRAMES)
                .map(|(key, _)| *key),
        );
        for key in &self.stale {
            self.lines.remove(key);
        }
    }

    /// Forgets every line: the fonts changed.
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// How many lines are cached.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether nothing is cached.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Makes room for a line: the least recently used goes.
    fn evict_oldest(&mut self) {
        if let Some(key) = self
            .lines
            .iter()
            .min_by_key(|(_, entry)| entry.used)
            .map(|(key, _)| *key)
        {
            self.lines.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(fonts: &Fonts) -> TextStyle {
        let font = fonts
            .select(crate::embedded::NOTO_SANS, 400)
            .expect("Noto Sans is embedded");
        TextStyle::new(font, 14.0)
    }

    #[test]
    fn a_line_is_laid_out_once_and_matches_a_fresh_layout() {
        let fonts = Fonts::with_embedded();
        let style = style(&fonts);
        let mut cache = LineCache::new();
        let mut fresh = TextLine::new();
        fresh.layout(&fonts, "Settings", &style);
        let width = cache.line(&fonts, "Settings", &style, None).width();
        assert_eq!(width, fresh.width());
        assert_eq!(
            cache.line(&fonts, "Settings", &style, None).glyphs(),
            fresh.glyphs()
        );
        assert_eq!(cache.len(), 1);
        // A cut, another size: other lines.
        let cut = cache.line(&fonts, "Settings", &style, Some(20.0)).width();
        assert!(cut <= 20.0);
        let mut bigger = style;
        bigger.size = 20.0;
        cache.line(&fonts, "Settings", &bigger, None);
        assert_eq!(cache.len(), 3);
    }

    #[test]
    fn a_line_that_fits_is_the_whole_line_at_every_width() {
        let fonts = Fonts::with_embedded();
        let style = style(&fonts);
        let mut cache = LineCache::new();
        let whole = cache.line(&fonts, "Settings", &style, None).clone();
        for width in 0..200 {
            let room = whole.width() + 0.25 * f32::from(u8::try_from(width).unwrap());
            assert_eq!(cache.line(&fonts, "Settings", &style, Some(room)), &whole);
        }
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn a_cut_line_is_laid_out_again_only_when_its_cut_moves() {
        let fonts = Fonts::with_embedded();
        let style = style(&fonts);
        let mut cache = LineCache::new();
        let text = "A label far too long for its room";
        let whole = cache.line(&fonts, text, &style, None).width();
        let mut fresh = TextLine::new();
        // Every quarter pixel from nothing to the whole width, as a drag would go.
        let (mut room, mut steps) = (0.0, 0);
        while room < whole {
            fresh.layout_truncated(&fonts, text, &style, room);
            assert_eq!(
                cache.line(&fonts, text, &style, Some(room)),
                &fresh,
                "{room}"
            );
            room += 0.25;
            steps += 1;
        }
        // One line per cut: the whole one, the empty one, and one per glyph kept at most.
        let glyphs = text.chars().count();
        assert!(cache.len() <= glyphs + 2, "{} lines", cache.len());
        assert!(steps > 4 * cache.len(), "{steps} rooms");
    }

    #[test]
    fn a_room_given_lately_is_not_measured_again() {
        // #496: a steady frame found each cut label's cut by measuring the whole line again.
        let fonts = Fonts::with_embedded();
        let style = style(&fonts);
        let mut cache = LineCache::new();
        let text = "A label far too long for its room";
        let cut = cache.line(&fonts, text, &style, Some(60.0)).clone();
        assert!(cut.width() <= 60.0);
        // Make the room remembered as cutting nothing: the cache trusts what it remembers.
        let whole = Key::new(text, &style);
        cache.lines.get_mut(&whole).unwrap().rooms[0] = Some((60.0_f32.to_bits(), None));
        let full = cache.line(&fonts, text, &style, None).width();
        assert_eq!(cache.line(&fonts, text, &style, Some(60.0)).width(), full);
        // Newer rooms push it out: measured again, it is cut as before.
        for room in [61.0, 62.0, 63.0, 64.0] {
            cache.line(&fonts, text, &style, Some(room));
        }
        assert_eq!(cache.line(&fonts, text, &style, Some(60.0)), &cut);
    }

    #[test]
    fn unused_lines_go_and_used_ones_stay() {
        let fonts = Fonts::with_embedded();
        let style = style(&fonts);
        let mut cache = LineCache::new();
        cache.line(&fonts, "Gone", &style, None);
        for _ in 0..KEEP_FRAMES + 64 {
            cache.line(&fonts, "Kept", &style, None);
            cache.end_frame();
        }
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.line(&fonts, "Kept", &style, None).glyphs().len(), 4);
    }

    #[test]
    fn the_cache_stays_bounded() {
        let fonts = Fonts::with_embedded();
        let style = style(&fonts);
        let mut cache = LineCache::new();
        for number in 0..MAX_LINES + 10 {
            cache.line(&fonts, &number.to_string(), &style, None);
        }
        assert_eq!(cache.len(), MAX_LINES);
    }
}
