//! Offline multi-region Almanac & Traditional Calendar engine (1900–2100).
//!
//! Supports:
//! - Chinese Lunar Calendar (1900–2100 accurate lookup table, Ganzhi stem-branch, Zodiac, 24 Solar Terms, traditional festivals)
//! - Japanese Wareki (令和/平成) + Rokuyo (大安/友引/先胜/佛灭/先负/赤口)
//! - Islamic Tabular Hijri Calendar (希吉来历)
//! - Thai Buddhist Era Calendar (佛历)
//! - ISO Week / Western Calendar
//! - Timezone offset adjustment (`utc_offset_seconds`) so manually selected world cities show true local date & time!

use std::time::{SystemTime, UNIX_EPOCH};

/// Standard 1900–2100 Chinese Lunar bit-packed lookup table (origin: 1900-01-31 = Lunar 1900-01-01).
/// - Bits 0..3:   leap month (1..12, or 0 if none)
/// - Bits 4..15:  12 regular months (bit 15 = month 1 .. bit 4 = month 12; 1 = 30 days, 0 = 29 days)
/// - Bit 16:      leap month length (1 = 30 days, 0 = 29 days)
#[rustfmt::skip]
const LUNAR_INFO: [u32; 201] = [
    // 1900..1909
    0x04bd8, 0x04ae0, 0x0a570, 0x054d5, 0x0d260, 0x0d950, 0x16554, 0x056a0, 0x09ad0, 0x055d2,
    // 1910..1919
    0x04ae0, 0x0a5b6, 0x0a4d0, 0x0d250, 0x1d255, 0x0b540, 0x0d6a0, 0x0ada2, 0x095b0, 0x14977,
    // 1920..1929
    0x04970, 0x0a4b0, 0x0b4b5, 0x06a50, 0x06d40, 0x1ab54, 0x02b60, 0x09570, 0x052f2, 0x04970,
    // 1930..1939
    0x06566, 0x0d4a0, 0x0ea50, 0x06e95, 0x05ad0, 0x02b60, 0x186e3, 0x092e0, 0x1c8d7, 0x0c950,
    // 1940..1949
    0x0d4a0, 0x1d8a6, 0x0b550, 0x056a0, 0x1a5b4, 0x025d0, 0x092d0, 0x0d2b2, 0x0a950, 0x0b557,
    // 1950..1959
    0x06ca0, 0x0b550, 0x15355, 0x04da0, 0x0a5b0, 0x14573, 0x052b0, 0x0a9a8, 0x0e950, 0x06aa0,
    // 1960..1969
    0x0aea6, 0x0ab50, 0x04b60, 0x0aae4, 0x0a570, 0x05260, 0x0f263, 0x0d950, 0x05b57, 0x056a0,
    // 1970..1979
    0x096d0, 0x04dd5, 0x04ad0, 0x0a4d0, 0x0d4d4, 0x0d250, 0x0d558, 0x0b540, 0x0b6a0, 0x195a6,
    // 1980..1989
    0x095b0, 0x049b0, 0x0a974, 0x0a4b0, 0x0b27a, 0x06a50, 0x06d40, 0x0af46, 0x0ab60, 0x09570,
    // 1990..1999
    0x04af5, 0x04970, 0x064b0, 0x074a3, 0x0ea50, 0x06b58, 0x05ac0, 0x0ab60, 0x096d5, 0x092e0,
    // 2000..2009
    0x0c960, 0x0d954, 0x0d4a0, 0x0da50, 0x07552, 0x056a0, 0x0abb7, 0x025d0, 0x092d0, 0x0cab5,
    // 2010..2019
    0x0a950, 0x0b4a0, 0x0baa4, 0x0ad50, 0x055d9, 0x04ba0, 0x0a5b0, 0x15176, 0x052b0, 0x0a930,
    // 2020..2029
    0x07954, 0x06aa0, 0x0ad50, 0x05b52, 0x04b60, 0x0a6e6, 0x0a4e0, 0x0d260, 0x0ea65, 0x0d530,
    // 2030..2039
    0x05aa0, 0x076a3, 0x096d0, 0x04afb, 0x04ad0, 0x0a4d0, 0x1d0b6, 0x0d250, 0x0d520, 0x0dd45,
    // 2040..2049
    0x0b5a0, 0x056d0, 0x055b2, 0x049b0, 0x0a577, 0x0a4b0, 0x0aa50, 0x1b255, 0x06d20, 0x0ada0,
    // 2050..2059
    0x14b63, 0x09370, 0x049f8, 0x04970, 0x064b0, 0x168a6, 0x0ea50, 0x06b20, 0x1a6c4, 0x0aae0,
    // 2060..2069
    0x0a2e0, 0x0d2e3, 0x0c960, 0x0d557, 0x0d4a0, 0x0da50, 0x05d55, 0x056a0, 0x0a6d0, 0x055d4,
    // 2070..2079
    0x052d0, 0x0a9b8, 0x0a950, 0x0b4a0, 0x0b6a6, 0x0ad50, 0x055a0, 0x0aba4, 0x0a5b0, 0x052b0,
    // 2080..2089
    0x0b273, 0x06930, 0x07337, 0x06aa0, 0x0ad50, 0x14b55, 0x04b60, 0x0a570, 0x054e4, 0x0d160,
    // 2090..2099
    0x0e968, 0x0d520, 0x0daa0, 0x16aa6, 0x056d0, 0x04ae0, 0x0a9d4, 0x0a2d0, 0x0d150, 0x0f252,
    // 2100
    0x0d520,
];

const STEMS: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
const BRANCHES: [&str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
const ZODIAC: [&str; 12] = ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];
const LUNAR_MONTHS: [&str; 12] = [
    "正月", "二月", "三月", "四月", "五月", "六月",
    "七月", "八月", "九月", "十月", "冬月", "腊月",
];
const LUNAR_DAYS: [&str; 30] = [
    "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十",
    "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十",
    "廿一", "廿二", "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
];
const WEEKDAYS_EN: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const WEEKDAYS_ZH: [&str; 7] = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
const ROKUYO: [&str; 6] = ["大安", "赤口", "先胜", "友引", "先负", "佛灭"];

const SOLAR_TERM_NAMES: [&str; 24] = [
    "小寒", "大寒", "立春", "雨水", "惊蛰", "春分",
    "清明", "谷雨", "立夏", "小满", "芒种", "夏至",
    "小暑", "大暑", "立秋", "处暑", "白露", "秋分",
    "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
];

/// Approximate 21st-century solar term C-constants for fast offline solar term detection.
const SOLAR_TERM_C21: [f64; 24] = [
    5.4055, 20.12, 3.87, 18.73, 5.63, 20.646,
    4.81, 20.1, 5.52, 21.04, 5.678, 21.37,
    7.108, 22.83, 7.5, 23.13, 7.646, 23.042,
    8.318, 23.438, 7.438, 22.36, 7.18, 21.94,
];

#[derive(Debug, Clone)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 0 = Sunday .. 6 = Saturday
    pub weekday: usize,
}

impl LocalDateTime {
    /// Compute current date/time in a target UTC offset (in seconds, e.g. +28800 for UTC+8).
    /// If `utc_offset_secs` is `None`, uses the Windows host's local clock directly.
    pub fn now_with_offset(utc_offset_secs: Option<i32>) -> Self {
        if let Some(offset) = utc_offset_secs {
            let secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
                + (offset as i64);
            return Self::from_unix_local(secs);
        }
        // Fallback: use Windows local clock
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st) };
        Self {
            year: st.wYear as i32,
            month: st.wMonth as u32,
            day: st.wDay as u32,
            hour: st.wHour as u32,
            minute: st.wMinute as u32,
            second: st.wSecond as u32,
            weekday: (st.wDayOfWeek as usize) % 7,
        }
    }

    pub fn from_unix_local(local_secs: i64) -> Self {
        let days = local_secs.div_euclid(86_400);
        let sod = local_secs.rem_euclid(86_400) as u32;
        let (year, month, day) = civil_from_days(days);
        // 1970-01-01 was Thursday (4)
        let weekday = (days + 4).rem_euclid(7) as usize;
        Self {
            year,
            month,
            day,
            hour: sod / 3600,
            minute: (sod % 3600) / 60,
            second: sod % 60,
            weekday,
        }
    }

    pub fn date_ascii(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {}",
            self.year, self.month, self.day, WEEKDAYS_EN[self.weekday]
        )
    }

    pub fn time_ascii(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }

    pub fn weekday_zh(&self) -> &'static str {
        WEEKDAYS_ZH[self.weekday]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LunarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub is_leap: bool,
}

impl LunarDate {
    pub fn ganzhi_short(&self) -> String {
        let offset = (self.year - 4).rem_euclid(60) as usize;
        format!(
            "{}{}{}",
            STEMS[offset % 10],
            BRANCHES[offset % 12],
            ZODIAC[offset % 12]
        )
    }

    pub fn month_day_str(&self) -> String {
        let m = LUNAR_MONTHS[((self.month.saturating_sub(1)) as usize).min(11)];
        let d = LUNAR_DAYS[((self.day.saturating_sub(1)) as usize).min(29)];
        if self.is_leap {
            format!("闰{m}{d}")
        } else {
            format!("{m}{d}")
        }
    }

    pub fn rokuyo(&self) -> &'static str {
        ROKUYO[((self.month + self.day) as usize) % 6]
    }

    pub fn festival(&self) -> Option<&'static str> {
        if self.is_leap {
            return None;
        }
        match (self.month, self.day) {
            (1, 1) => Some("春节"),
            (1, 15) => Some("元宵"),
            (2, 2) => Some("龙抬头"),
            (5, 5) => Some("端午"),
            (7, 7) => Some("七夕"),
            (7, 15) => Some("中元"),
            (8, 15) => Some("中秋"),
            (9, 9) => Some("重阳"),
            (12, 8) => Some("腊八"),
            (12, 23) => Some("小年"),
            (12, 29 | 30) => {
                // Check if last day of lunar year (除夕)
                let last = lunar_month_days(self.year, 12);
                if self.day == last {
                    Some("除夕")
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

/// Convert Gregorian date (1900-01-31 .. 2100-12-31) to Chinese Lunar date.
pub fn gregorian_to_lunar(year: i32, month: u32, day: u32) -> Option<LunarDate> {
    let base_days = days_from_civil(1900, 1, 31);
    let target_days = days_from_civil(year, month, day);
    let mut offset = target_days - base_days;
    if offset < 0 {
        return None;
    }

    let mut l_year = 1900i32;
    while l_year <= 2100 {
        let ydays = lunar_year_days(l_year) as i64;
        if offset < ydays {
            break;
        }
        offset -= ydays;
        l_year += 1;
    }
    if l_year > 2100 {
        return None;
    }

    let leap_m = lunar_leap_month(l_year);
    let mut is_leap = false;
    let mut l_month = 1u32;

    while l_month <= 12 {
        let mdays = if is_leap {
            lunar_leap_days(l_year) as i64
        } else {
            lunar_month_days(l_year, l_month) as i64
        };
        if offset < mdays {
            break;
        }
        offset -= mdays;
        if leap_m > 0 && l_month == leap_m && !is_leap {
            is_leap = true;
        } else {
            if is_leap {
                is_leap = false;
            }
            l_month += 1;
        }
    }

    Some(LunarDate {
        year: l_year,
        month: l_month,
        day: (offset as u32) + 1,
        is_leap,
    })
}

fn lunar_leap_month(year: i32) -> u32 {
    LUNAR_INFO[(year - 1900) as usize] & 0xF
}

fn lunar_leap_days(year: i32) -> u32 {
    if lunar_leap_month(year) != 0 {
        if (LUNAR_INFO[(year - 1900) as usize] & 0x10000) != 0 {
            30
        } else {
            29
        }
    } else {
        0
    }
}

fn lunar_month_days(year: i32, month: u32) -> u32 {
    if (LUNAR_INFO[(year - 1900) as usize] & (0x10000 >> month)) != 0 {
        30
    } else {
        29
    }
}

fn lunar_year_days(year: i32) -> u32 {
    let mut sum = 348u32;
    let info = LUNAR_INFO[(year - 1900) as usize];
    let mut bit = 0x8000u32;
    while bit > 0x8 {
        if (info & bit) != 0 {
            sum += 1;
        }
        bit >>= 1;
    }
    sum + lunar_leap_days(year)
}

/// Detect 24 Solar Term on a given Gregorian date (accurate for 2000–2099).
pub fn solar_term(year: i32, month: u32, day: u32) -> Option<&'static str> {
    if !(2000..=2099).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let y = (year % 100) as f64;
    let leap_adj = ((year % 100) - 1) / 4;
    let idx1 = ((month - 1) * 2) as usize;
    let idx2 = idx1 + 1;
    let d1 = (y * 0.2422 + SOLAR_TERM_C21[idx1]) as i32 - leap_adj;
    let d2 = (y * 0.2422 + SOLAR_TERM_C21[idx2]) as i32 - leap_adj;
    if day as i32 == d1 {
        Some(SOLAR_TERM_NAMES[idx1])
    } else if day as i32 == d2 {
        Some(SOLAR_TERM_NAMES[idx2])
    } else {
        None
    }
}

/// Tabular Islamic Hijri date (Kuwaiti algorithm, clean offline approximation).
pub fn gregorian_to_hijri(year: i32, month: u32, day: u32) -> (i32, u32, u32) {
    let jd = days_from_civil(year, month, day) + 2_440_588;
    let l = jd - 1_948_440 + 10_632;
    let n = (l - 1) / 10_631;
    let l = l - 10_631 * n + 354;
    let j = ((10_985 - l) / 5_316) * ((50 * l) / 17_719) + (l / 5_670) * ((43 * l) / 15_238);
    let l = l - ((30 - j) / 15) * ((17_719 * j) / 50) - (j / 16) * ((15_238 * j) / 43) + 29;
    let h_month = (24 * l) / 709;
    let h_day = l - (709 * h_month) / 24;
    let h_year = 30 * n + j - 30;
    (h_year as i32, h_month as u32, h_day as u32)
}

/// Format regional traditional/custom calendar line based on mode & ISO country code.
/// Modes: `"auto"`, `"chinese_lunar"`, `"japanese_wareki"`, `"islamic_hijri"`, `"thai_buddhist"`, `"western"`.
pub fn format_custom_calendar(dt: &LocalDateTime, mode: &str, country_code: &str) -> String {
    let effective = if mode.eq_ignore_ascii_case("auto") {
        match country_code.to_ascii_uppercase().as_str() {
            "JP" => "japanese_wareki",
            "TH" => "thai_buddhist",
            "SA" | "AE" | "QA" | "KW" | "OM" | "EG" | "ID" | "PK" | "TR" | "MA" => "islamic_hijri",
            "" | "CN" | "HK" | "MO" | "TW" | "SG" | "MY" | "KR" | "VN" => "chinese_lunar",
            _ => "western",
        }
    } else {
        mode
    };

    match effective {
        "japanese_wareki" => {
            let era = if dt.year >= 2019 {
                format!("令和{}年", dt.year - 2018)
            } else {
                format!("平成{}年", dt.year - 1988)
            };
            let rokuyo = gregorian_to_lunar(dt.year, dt.month, dt.day)
                .map(|l| l.rokuyo())
                .unwrap_or("");
            format!("{era} {rokuyo} {}", dt.weekday_zh())
        }
        "thai_buddhist" => {
            format!("佛历{}年 {}月{}日", dt.year + 543, dt.month, dt.day)
        }
        "islamic_hijri" => {
            let (hy, hm, hd) = gregorian_to_hijri(dt.year, dt.month, dt.day);
            format!("伊历{hy}年{hm}月{hd}日")
        }
        "western" => {
            let doy = day_of_year(dt.year, dt.month, dt.day);
            let week = (doy + 6) / 7;
            format!("第{week}周 · {}", dt.weekday_zh())
        }
        _ => {
            // Chinese Lunar + Ganzhi/Zodiac + Solar Term or Traditional Festival
            if let Some(lunar) = gregorian_to_lunar(dt.year, dt.month, dt.day) {
                let tag = lunar
                    .festival()
                    .or_else(|| solar_term(dt.year, dt.month, dt.day))
                    .or_else(|| gregorian_festival(dt.month, dt.day));
                match tag {
                    Some(t) => format!("{} {}·{}", lunar.month_day_str(), t, lunar.ganzhi_short()),
                    None => format!("{} {}", lunar.month_day_str(), lunar.ganzhi_short()),
                }
            } else {
                dt.weekday_zh().to_string()
            }
        }
    }
}

fn gregorian_festival(month: u32, day: u32) -> Option<&'static str> {
    match (month, day) {
        (1, 1) => Some("元旦"),
        (5, 1) => Some("劳动节"),
        (10, 1) => Some("国庆"),
        (12, 25) => Some("圣诞"),
        _ => None,
    }
}

fn day_of_year(year: i32, month: u32, day: u32) -> u32 {
    (days_from_civil(year, month, day) - days_from_civil(year, 1, 1) + 1) as u32
}

/// Howard Hinnant's civil date <-> days since 1970-01-01 algorithms.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let d = d as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_2026_chinese_lunar_dates() {
        // 2026-02-17 = 丙午马年 正月初一 (春节)
        let cny = gregorian_to_lunar(2026, 2, 17).unwrap();
        assert_eq!((cny.year, cny.month, cny.day, cny.is_leap), (2026, 1, 1, false));
        assert_eq!(cny.ganzhi_short(), "丙午马");
        assert_eq!(cny.festival(), Some("春节"));

        // 2026-12-29 = 丙午马年 冬月廿一
        let today = gregorian_to_lunar(2026, 12, 29).unwrap();
        assert_eq!((today.year, today.month, today.day, today.is_leap), (2026, 11, 21, false));
        assert_eq!(today.month_day_str(), "冬月廿一");
        assert_eq!(today.ganzhi_short(), "丙午马");
    }

    #[test]
    fn verify_regional_custom_calendars() {
        let dt = LocalDateTime {
            year: 2026,
            month: 12,
            day: 29,
            hour: 21,
            minute: 0,
            second: 0,
            weekday: 2,
        };
        assert_eq!(format_custom_calendar(&dt, "auto", "CN"), "冬月廿一 丙午马");
        assert!(format_custom_calendar(&dt, "auto", "JP").starts_with("令和8年"));
        assert!(format_custom_calendar(&dt, "auto", "TH").starts_with("佛历2569年"));
        assert!(format_custom_calendar(&dt, "auto", "SA").starts_with("伊历"));
    }
}
