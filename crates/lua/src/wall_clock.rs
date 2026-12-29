//! `GameLib.GetLocalTime` and `GameLib.GetServerTime`: the wall clock as a date table.
//!
//! Both build their table with `FUN_1406f7570` from a Win32 `SYSTEMTIME`: `nYear`, `nMonth`, `nDay`, `nDayOfWeek`
//! (`wDayOfWeek + 1`, so Sunday is 1), `nHour`, `nMinute`, `nSecond`, and `strFormattedTime`, the time as
//! `GetTimeFormatW` gives it for the client's locale (`FUN_14034c150`, LCID `DAT_140c7aac0 + 0xc`, default format),
//! left out when formatting fails.
//!
//! - `GetLocalTime` (`FUN_1406f7920`): Win32 `GetLocalTime`.
//! - `GetServerTime` (`FUN_1406f78b0`): `GetSystemTimeAsFileTime` plus the server offset `DAT_140c658b8`, through
//!   `FileTimeToSystemTime`. The offset is set from 0x0117 CharacterList's first field, the server's `FILETIME`,
//!   less the client's (`FUN_140021540`); it is 0 before any list, so the time is UTC.
//!
//! The library reads no clock itself: the host attaches a [`WallClock`] to the [`GameInfo`](crate::GameInfo). Without
//! one, both natives raise.
//!
//! **PROVISIONAL**: if `FileTimeToSystemTime` fails (a time past the year 30827) the client builds its table from an
//! uninitialised `SYSTEMTIME`; here every field is 0.

use mlua::{Lua, Table};

/// A Win32 `SYSTEMTIME`'s fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CivilTime {
    pub year: u16,
    pub month: u16,
    /// 0 Sunday .. 6 Saturday.
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millis: u16,
}

/// The host's wall clock.
pub trait WallClock: std::fmt::Debug {
    /// Win32 `GetLocalTime`.
    fn local_now(&self) -> CivilTime;
    /// Win32 `GetSystemTimeAsFileTime`: 100 ns ticks since 1601-01-01 UTC.
    fn utc_now(&self) -> u64;
    /// `GetTimeFormatW(locale, 0, time, NULL, ...)`, `None` when it fails.
    fn format_time(&self, time: &CivilTime) -> Option<String>;
    /// `GetDateFormatW(locale, 0, time, NULL, ...)`, `None` when it fails or the host has no such thing.
    fn format_date(&self, _time: &CivilTime) -> Option<String> {
        None
    }
}

/// `FileTimeToSystemTime`: `None` for a time with the top bit set, which it refuses.
pub fn civil_from_filetime(ft: u64) -> Option<CivilTime> {
    if ft >> 63 != 0 {
        return None;
    }
    let ms_total = ft / 10_000;
    let millis = (ms_total % 1000) as u16;
    let secs = ms_total / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // 1601-01-01 was a Monday.
    let day_of_week = ((days + 1) % 7) as u16;
    // Days since 0000-03-01 in the proleptic Gregorian calendar: 1601-01-01 is day 584_694.
    let z = days as i64 + 584_694;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u16;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u16;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as u16;
    Some(CivilTime {
        year,
        month,
        day_of_week,
        day,
        hour: (rem / 3600) as u16,
        minute: (rem % 3600 / 60) as u16,
        second: (rem % 60) as u16,
        millis,
    })
}

/// A `Time` (`FUN_140184510`): a `FILETIME`. `__eq` / `__lt` (`FUN_140184850` / `FUN_1401848d0`) compare it as an
/// unsigned number; `__tostring` (`FUN_1401846b0`) is the local date and time in the user's locale
/// (`FileTimeToLocalFileTime`, `GetDateFormatW` + " " + `GetTimeFormatW`).
/// **PROVISIONAL:** the date is `M/D/YYYY` (the en-US short date) whatever the locale; the time goes through the host's
/// [`WallClock::format_time`] (`H:MM:SS` in UTC without a clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaTime(pub u64);

impl mlua::UserData for LuaTime {
    fn add_methods<M: mlua::UserDataMethods<Self>>(m: &mut M) {
        fn time_of(v: &mlua::Value) -> Option<u64> {
            match v {
                mlua::Value::UserData(ud) => ud.borrow::<LuaTime>().ok().map(|t| t.0),
                _ => None,
            }
        }
        m.add_meta_function(mlua::MetaMethod::Eq, |_, (a, b): (mlua::Value, mlua::Value)| {
            Ok(matches!((time_of(&a), time_of(&b)), (Some(a), Some(b)) if a == b))
        });
        m.add_meta_function(mlua::MetaMethod::Lt, |_, (a, b): (mlua::Value, mlua::Value)| {
            Ok(matches!((time_of(&a), time_of(&b)), (Some(a), Some(b)) if a < b))
        });
        m.add_meta_method(mlua::MetaMethod::ToString, |lua, this, ()| {
            let clock = crate::unit::units(lua).and_then(|u| u.wall_clock.borrow().clone());
            let clock = clock.as_ref().map(|c| &**c as &dyn WallClock);
            date_time_text(clock, this.0)
                .ok_or_else(|| mlua::Error::runtime("Could not convert time to a SDateTime"))
        });
    }
}

/// The days from 1601-01-01 to a date of the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 584_694
}

/// What `FileTimeToLocalFileTime` adds, in minutes: the clock's local time less its UTC one, now. 0 for a clock that has no
/// local time.
fn local_offset_minutes(clock: &dyn WallClock) -> i64 {
    let l = clock.local_now();
    if l.month == 0 {
        return 0;
    }
    let local = days_from_civil(l.year.into(), l.month.into(), l.day.into()) * 1440
        + i64::from(l.hour) * 60
        + i64::from(l.minute);
    // The two are read one after the other: a minute may pass between, and offsets are quarters of an hour.
    let off = local - (clock.utc_now() / 600_000_000) as i64;
    (off as f64 / 15.0).round() as i64 * 15
}

/// A `FILETIME` as [`LuaTime`] prints it (`FUN_14034bfc0` after `FileTimeToLocalFileTime`), `None` for one that is no date.
fn date_time_text(clock: Option<&dyn WallClock>, ft: u64) -> Option<String> {
    let offset = clock.map_or(0, local_offset_minutes);
    let t = civil_from_filetime(ft.checked_add_signed(offset * 600_000_000)?)?;
    let time = clock.and_then(|c| c.format_time(&t));
    let time = time.unwrap_or_else(|| format!("{}:{:02}:{:02}", t.hour, t.minute, t.second));
    Some(format!("{}/{}/{} {time}", t.month, t.day, t.year))
}

impl crate::unit::Units {
    /// A `FILETIME` as text ([`LuaTime`]), by the store's wall clock.
    pub(crate) fn date_time_text(&self, ft: u64) -> Option<String> {
        let clock = self.wall_clock.borrow().clone();
        date_time_text(clock.as_ref().map(|c| &**c as &dyn WallClock), ft)
    }

    /// Gives the store the host's wall clock, which the path manager's last change (0x06BC, `mgr + 0x30`) is
    /// timed by. Shared across threads, as the store is built on a loading thread.
    pub fn set_wall_clock(&self, clock: std::sync::Arc<dyn WallClock + Send + Sync>) {
        *self.wall_clock.borrow_mut() = Some(clock);
    }

    /// `GetSystemTimeAsFileTime` from the store's wall clock, `None` without one.
    pub(crate) fn utc_now(&self) -> Option<u64> {
        self.wall_clock.borrow().as_ref().map(|c| c.utc_now())
    }
}

/// `FUN_1406f7570`.
fn time_table(lua: &Lua, clock: &dyn WallClock, t: &CivilTime) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("nYear", t.year)?;
    table.set("nMonth", t.month)?;
    table.set("nDay", t.day)?;
    table.set("nDayOfWeek", t.day_of_week + 1)?;
    table.set("nHour", t.hour)?;
    table.set("nMinute", t.minute)?;
    table.set("nSecond", t.second)?;
    if let Some(s) = clock.format_time(t) {
        table.set("strFormattedTime", s)?;
    }
    Ok(table)
}

fn clock_of(info: &crate::GameInfo) -> mlua::Result<std::rc::Rc<dyn WallClock>> {
    info.wall_clock
        .borrow()
        .clone()
        .ok_or_else(|| mlua::Error::runtime("GameLib time natives need a wall clock (GameInfo::wall_clock)"))
}

/// Adds `GetLocalTime` and `GetServerTime` to `GameLib`.
pub(crate) fn add_time_natives(lua: &Lua, t: &Table, info: std::rc::Rc<crate::GameInfo>) -> mlua::Result<()> {
    let i = std::rc::Rc::clone(&info);
    // FUN_1406f7920.
    t.set(
        "GetLocalTime",
        lua.create_function(move |lua, ()| {
            let clock = clock_of(&i)?;
            time_table(lua, &*clock, &clock.local_now())
        })?,
    )?;
    // FUN_1406f78b0.
    t.set(
        "GetServerTime",
        lua.create_function(move |lua, ()| {
            let clock = clock_of(&info)?;
            let ft = clock.utc_now().wrapping_add(info.server_time_offset.get() as u64);
            time_table(lua, &*clock, &civil_from_filetime(ft).unwrap_or_default())
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Clock {
        local: CivilTime,
        utc: u64,
    }

    impl WallClock for Clock {
        fn local_now(&self) -> CivilTime {
            self.local
        }
        fn utc_now(&self) -> u64 {
            self.utc
        }
        fn format_time(&self, _: &CivilTime) -> Option<String> {
            None
        }
    }

    #[test]
    fn a_time_is_printed_in_the_clock_s_zone() {
        // 2024-02-29 13:05:09 UTC.
        let utc = 133_536_855_092_500_000;
        // 2016-01-05 10:00:00 UTC.
        let date = 130_964_616_000_000_000;
        let shown = |local| date_time_text(Some(&Clock { local, utc }), date).unwrap();
        let at = |month, day, hour, minute| CivilTime { year: 2024, month, day, hour, minute, ..CivilTime::default() };
        assert_eq!(shown(at(2, 29, 8, 5)), "1/5/2016 5:00:00");
        // India, and an island where it is tomorrow; the local time was read a minute after.
        assert_eq!(shown(at(2, 29, 18, 35)), "1/5/2016 15:30:00");
        assert_eq!(shown(at(3, 1, 3, 6)), "1/6/2016 0:00:00");
        // No zone without a local time or a clock.
        assert_eq!(shown(CivilTime::default()), "1/5/2016 10:00:00");
        assert_eq!(date_time_text(None, date).unwrap(), "1/5/2016 10:00:00");
    }
}
