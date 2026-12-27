//! The previews of the recent documents ([ADR 0031](../../../../docs/adr/0031-koebi-document-file.md)):
//! the page each was saved with, read from its file on a thread of its own and shown beside its
//! name, in place of its icon.
//!
//! - **Read at the size they show at:** the side of a preview in the window's physical pixels,
//!   which the first frame gives. A document whose file was not found, saved without a preview
//!   or whose preview cannot be read keeps its icon; a failure is logged ([`read_preview`]).
//! - **Read again** when the document was saved since, or at another side (the window moved to
//!   a screen of another scale); what a thread reads for a batch no longer awaited is dropped.
//! - **One atlas for them all**, of [`SLOTS`] cells of that side, a texel of space between
//!   them: a document keeps its cell while it stays in the list, one that comes takes a cell
//!   left free. The window's GPU uploads what was read ([`RecentAtlas`]); its row shows it
//!   from the next frame.
//!
//! Waiting for a thread is a look at a channel once an iteration ([`RecentPreviews::poll`]),
//! which allocates nothing. A thread tells when it is done with its batch however it ends, so
//! the application stops looking.

mod atlas;
mod read;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use koebi_core::{Rect, Vec2};
use koebi_render::ImageId;

pub(crate) use atlas::RecentAtlas;
#[cfg(test)]
pub(super) use read::painted;
pub(crate) use read::{Thumbnail, read_preview};

/// The cells of the atlas: one for each document the list keeps.
pub(crate) const SLOTS: u32 = 20;

/// The atlas's columns of cells; its rows hold the rest.
const COLUMNS: u32 = 5;

/// What reads a document's preview at a side: its thumbnail, if it has one.
pub(crate) type Reader = fn(&Path, u32) -> Option<Thumbnail>;

/// What a reading thread sends.
#[derive(Debug)]
enum Message {
    /// The preview of a document of its batch, if it has one.
    Read {
        batch: u64,
        path: PathBuf,
        thumbnail: Option<Thumbnail>,
    },
    /// The thread is done with its batch, however it ended.
    Done(u64),
}

/// The previews of the documents a splash screen lists, kept while it shows.
#[derive(Debug)]
pub(crate) struct RecentPreviews {
    /// The side they are read at, in physical pixels: 0 until a frame asks for one.
    side: u32,
    /// A cell for each document of the list whose file was found.
    cells: Vec<Cell>,
    /// What reads a preview, on the reading threads.
    reader: Reader,
    /// The number of the last batch given to a thread.
    batch: u64,
    /// Given to each reading thread.
    sender: Sender<Message>,
    /// What the reading threads sent.
    receiver: Receiver<Message>,
    /// The atlas the window's GPU uploaded them into, and the side of its cells.
    atlas: Option<(ImageId, u32)>,
}

/// A document's cell.
#[derive(Debug)]
struct Cell {
    path: PathBuf,
    /// When its file was last saved, as the list read it.
    modified: Option<SystemTime>,
    /// Its place in the atlas.
    slot: u32,
    state: State,
}

/// Where a document's preview is.
#[derive(Debug)]
enum State {
    /// To read, once a side is known.
    Unread,
    /// The thread of this batch reads it.
    Reading(u64),
    /// Read: nothing to show, its icon shows.
    Nothing,
    /// Read, uploaded into the atlas (`is_uploaded`) or waiting to be. Kept for an atlas made
    /// anew, as when the window's renderer is.
    Read {
        thumbnail: Thumbnail,
        is_uploaded: bool,
    },
}

/// A preview to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Preview {
    /// The atlas holding it.
    pub(crate) image: ImageId,
    /// Its part of the atlas, 0 to 1 from its top left corner.
    pub(crate) uv: Rect,
    /// Its size, in texels: in physical pixels, drawn one texel a pixel.
    pub(crate) size: Vec2,
}

impl Default for RecentPreviews {
    fn default() -> Self {
        Self::new(read_preview)
    }
}

impl RecentPreviews {
    /// No previews yet, read by `reader` once asked for.
    pub(crate) fn new(reader: Reader) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            side: 0,
            cells: Vec::new(),
            reader,
            batch: 0,
            sender,
            receiver,
            atlas: None,
        }
    }

    /// The documents of the list from now on, those whose files were found, each with when it
    /// was last saved: one kept keeps its cell, and its preview unless it was saved since; one
    /// new is read.
    pub(crate) fn set_documents<'a>(
        &mut self,
        documents: impl Iterator<Item = (&'a Path, Option<SystemTime>)> + Clone,
    ) {
        self.cells
            .retain(|cell| documents.clone().any(|(path, _)| path == cell.path));
        for (path, modified) in documents {
            if let Some(cell) = self.cells.iter_mut().find(|cell| cell.path == path) {
                if cell.modified != modified {
                    cell.modified = modified;
                    cell.state = State::Unread;
                }
                continue;
            }
            let Some(slot) = (0..SLOTS).find(|&slot| self.cells.iter().all(|c| c.slot != slot))
            else {
                break;
            };
            self.cells.push(Cell {
                path: path.to_path_buf(),
                modified,
                slot,
                state: State::Unread,
            });
        }
        self.start();
    }

    /// Asks for the previews at `side` physical pixels: read again at another side. A
    /// comparison otherwise, every frame.
    pub(crate) fn ask(&mut self, side: u32) {
        if side == self.side {
            return;
        }
        self.side = side;
        for cell in &mut self.cells {
            cell.state = State::Unread;
        }
        self.start();
    }

    /// Takes what the reading threads sent since the last call. Returns `true` when a preview
    /// arrived: the window's GPU uploads it.
    pub(crate) fn poll(&mut self) -> bool {
        let mut has_arrived = false;
        while let Ok(message) = self.receiver.try_recv() {
            has_arrived |= self.take(message);
        }
        has_arrived
    }

    /// Takes what a reading thread sent. Returns `true` when it is a preview to show.
    fn take(&mut self, message: Message) -> bool {
        let side = self.side;
        match message {
            Message::Read {
                batch,
                path,
                thumbnail,
            } => {
                // Read for a batch no longer awaited: another side, a newer save, a document
                // gone from the list.
                let Some(cell) = self.cells.iter_mut().find(|cell| {
                    cell.path == path && matches!(cell.state, State::Reading(of) if of == batch)
                }) else {
                    return false;
                };
                let thumbnail = thumbnail.filter(|thumbnail| thumbnail.fits(side));
                let is_shown = thumbnail.is_some();
                cell.state = thumbnail.map_or(State::Nothing, |thumbnail| State::Read {
                    thumbnail,
                    is_uploaded: false,
                });
                is_shown
            }
            // What its thread did not send, having failed: their icons.
            Message::Done(batch) => {
                let left = (self.cells.iter_mut())
                    .filter(|cell| matches!(cell.state, State::Reading(of) if of == batch));
                for cell in left {
                    cell.state = State::Nothing;
                }
                false
            }
        }
    }

    /// Whether a thread is still reading a preview: the application looks at its channel
    /// often until it is done.
    pub(crate) fn is_reading(&self) -> bool {
        (self.cells.iter()).any(|cell| matches!(cell.state, State::Reading(_)))
    }

    /// How many previews were read and not uploaded yet.
    fn waiting_count(&self) -> usize {
        (self.cells.iter())
            .filter(|cell| {
                matches!(
                    cell.state,
                    State::Read {
                        is_uploaded: false,
                        ..
                    }
                )
            })
            .count()
    }

    /// The preview of the document `path`, once uploaded.
    pub(crate) fn preview(&self, path: &Path) -> Option<Preview> {
        let (image, side) = self.atlas?;
        let cell = self.cells.iter().find(|cell| cell.path == path)?;
        let State::Read {
            thumbnail,
            is_uploaded: true,
        } = &cell.state
        else {
            return None;
        };
        let (x, y) = origin(cell.slot, side);
        let extent = extent(side);
        #[allow(
            clippy::cast_precision_loss,
            reason = "an atlas and thumbnails of a few thousand texels at most"
        )]
        let (uv, size) = (
            Rect::from_origin_size(
                Vec2::new(x as f32 / extent.0 as f32, y as f32 / extent.1 as f32),
                Vec2::new(
                    thumbnail.width as f32 / extent.0 as f32,
                    thumbnail.height as f32 / extent.1 as f32,
                ),
            ),
            Vec2::new(thumbnail.width as f32, thumbnail.height as f32),
        );
        Some(Preview { image, uv, size })
    }

    /// Starts a thread reading the previews to read, once a side is known, as a new batch.
    /// One that cannot start leaves their icons.
    fn start(&mut self) {
        if self.side == 0 {
            return;
        }
        let paths: Vec<PathBuf> = (self.cells.iter())
            .filter(|cell| matches!(cell.state, State::Unread))
            .map(|cell| cell.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        self.batch += 1;
        let (batch, side, reader) = (self.batch, self.side, self.reader);
        let done = Done {
            sender: self.sender.clone(),
            batch,
        };
        let spawned = std::thread::Builder::new()
            .name("recent previews".to_owned())
            .spawn(move || {
                for path in paths {
                    let thumbnail = reader(&path, side);
                    let read = Message::Read {
                        batch,
                        path,
                        thumbnail,
                    };
                    // The splash screen closed: nobody to tell.
                    if done.sender.send(read).is_err() {
                        return;
                    }
                }
            });
        let is_started = match spawned {
            Ok(_) => true,
            Err(error) => {
                koebi_core::warn!("the previews of recent documents are not read: {error}");
                false
            }
        };
        let unread = (self.cells.iter_mut()).filter(|cell| matches!(cell.state, State::Unread));
        for cell in unread {
            cell.state = if is_started {
                State::Reading(batch)
            } else {
                State::Nothing
            };
        }
    }

    /// Waits until no thread reads a preview, taking what they sent, for the tests.
    #[cfg(test)]
    pub(crate) fn wait(&mut self) {
        while self.is_reading() {
            let message = self
                .receiver
                .recv_timeout(std::time::Duration::from_secs(30))
                .expect("a preview read");
            self.take(message);
        }
    }

    /// Takes what was read as uploaded into `image`, the atlas of the current side, as the
    /// window's GPU would: for the tests of the rows that show them.
    #[cfg(test)]
    pub(crate) fn pretend_uploaded(&mut self, image: ImageId) {
        self.atlas = Some((image, self.side));
        for cell in &mut self.cells {
            if let State::Read { is_uploaded, .. } = &mut cell.state {
                *is_uploaded = true;
            }
        }
    }
}

/// Tells, as a reading thread ends however it ends (a panic unwinding it too), that it is done
/// with its batch.
struct Done {
    sender: Sender<Message>,
    batch: u64,
}

impl Drop for Done {
    fn drop(&mut self) {
        // The splash screen closed: nobody to tell.
        drop(self.sender.send(Message::Done(self.batch)));
    }
}

/// The top left texel of the cell `slot` in an atlas of cells of `side`.
const fn origin(slot: u32, side: u32) -> (u32, u32) {
    let pitch = side + 1;
    (slot % COLUMNS * pitch, slot / COLUMNS * pitch)
}

/// The size of an atlas of cells of `side`, in texels: its cells and the texel between them.
const fn extent(side: u32) -> (u32, u32) {
    let pitch = side + 1;
    (COLUMNS * pitch - 1, SLOTS.div_ceil(COLUMNS) * pitch - 1)
}

#[cfg(test)]
mod tests;
