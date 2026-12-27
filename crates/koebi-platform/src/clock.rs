//! Moments in the system's local time, written as the system prefers: when a recent document was
//! last saved, on the splash screen.
//!
//! SDL converts a moment to the local calendar ([`local_time`]). On Windows it also reads the
//! order of the date's parts and the hours' clock the person chose ([`DateStyle::system`]);
//! the application writes the moment that way, in its language.

use std::time::{SystemTime, UNIX_EPOCH};

use sdl3_sys::time::{SDL_DateTime, SDL_TimeToDateTime};

/// A moment in the system's local time, to the minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    /// The year.
    pub year: i32,
    /// The month, 1 to 12.
    pub month: u8,
    /// The day of the month, 1 to 31.
    pub day: u8,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute, 0 to 59.
    pub minute: u8,
}

/// `time` in the system's local time; `None` before 1970 or past what SDL converts.
pub fn local_time(time: SystemTime) -> Option<LocalTime> {
    let nanoseconds = i64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_nanos()).ok()?;
    let mut moment = SDL_DateTime::default();
    // SAFETY: `moment` is a valid out-pointer for the call; SDL keeps no pointer to it.
    if !unsafe { SDL_TimeToDateTime(nanoseconds, &raw mut moment, true) } {
        return None;
    }
    Some(LocalTime {
        year: moment.year,
        month: u8::try_from(moment.month).ok()?,
        day: u8::try_from(moment.day).ok()?,
        hour: u8::try_from(moment.hour).ok()?,
        minute: u8::try_from(moment.minute).ok()?,
    })
}

/// The order of a date's parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateOrder {
    /// 2026-12-27.
    #[default]
    YearMonthDay,
    /// 27/12/2026.
    DayMonthYear,
    /// 12/27/2026.
    MonthDayYear,
}

/// How dates and times are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateStyle {
    /// The order of the date's parts.
    pub order: DateOrder,
    /// Hours from 1 to 12 with AM and PM, rather than from 0 to 23.
    pub is_12_hours: bool,
}

impl DateStyle {
    /// The style the system prefers, as far as it tells: a slow call, made when a moment is
    /// about to be shown, not per frame.
    ///
    /// Windows tells the person's choice. Elsewhere SDL reads it from the C library's time
    /// locale, which a process starts without (and an Apple application opened from the Finder
    /// is never given): it would answer the C locale's month first, whatever the person's
    /// region. The default stands there, the order of ISO 8601 on a 24-hour clock, which no
    /// reader takes for another date.
    pub fn system() -> Self {
        #[cfg(windows)]
        {
            windows_style().unwrap_or_default()
        }
        #[cfg(not(windows))]
        {
            Self::default()
        }
    }
}

/// The style Windows' regional settings give, through SDL; `None` when SDL cannot tell.
#[cfg(windows)]
fn windows_style() -> Option<DateStyle> {
    use sdl3_sys::time::{
        SDL_DATE_FORMAT_DDMMYYYY, SDL_DATE_FORMAT_MMDDYYYY, SDL_DateFormat,
        SDL_GetDateTimeLocalePreferences, SDL_TIME_FORMAT_12HR, SDL_TimeFormat,
    };
    let mut date = SDL_DateFormat::default();
    let mut time = SDL_TimeFormat::default();
    // SAFETY: both are valid out-pointers for the call; SDL keeps no pointer to them.
    if !unsafe { SDL_GetDateTimeLocalePreferences(&raw mut date, &raw mut time) } {
        return None;
    }
    let order = if date == SDL_DATE_FORMAT_DDMMYYYY {
        DateOrder::DayMonthYear
    } else if date == SDL_DATE_FORMAT_MMDDYYYY {
        DateOrder::MonthDayYear
    } else {
        DateOrder::YearMonthDay
    };
    Some(DateStyle {
        order,
        is_12_hours: time == SDL_TIME_FORMAT_12HR,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_converts_to_the_local_calendar() {
        let moment = UNIX_EPOCH + std::time::Duration::from_hours(499_548);
        let local = local_time(moment).expect("a moment SDL converts");
        // Noon of 2026-12-27 in UTC is that day or the next in every time zone.
        assert_eq!((local.year, local.month), (2026, 12));
        assert!((27..=28).contains(&local.day), "{local:?}");
        assert_eq!(
            local_time(UNIX_EPOCH - std::time::Duration::from_secs(1)),
            None
        );
    }

    #[test]
    fn the_system_style_is_iso_where_the_system_cannot_tell_it() {
        let style = DateStyle::system();
        if cfg!(not(windows)) {
            assert_eq!(style, DateStyle::default());
        }
        assert_eq!(DateStyle::default().order, DateOrder::YearMonthDay);
        assert!(!DateStyle::default().is_12_hours);
    }
}
