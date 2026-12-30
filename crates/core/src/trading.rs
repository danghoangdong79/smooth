//! Live trading account snapshot written by `smooth_trading_feed.py`.
use crate::date::{Date, DAY};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradingPosition {
    pub symbol: String,
    pub side: String,
    pub volume: f64,
    pub open: f64,
    pub price: f64,
    pub sl: f64,
    pub tp: f64,
    pub profit: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SymbolAdr {
    pub range: f64,
    pub adr: f64,
    pub pct: f64,
    pub closed: bool,
    /// How far the price is from where the day began.
    pub net: Option<f64>,
}

/// The hours when the desks of a city work, from Monday to Friday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Asia,
    Europe,
    America,
}

impl Session {
    const ALL: [Session; 3] = [Session::Asia, Session::Europe, Session::America];

    pub fn name(self) -> &'static str {
        match self {
            Session::Asia => label("Asia", "Á"),
            Session::Europe => label("Europe", "Âu"),
            Session::America => label("America", "Mỹ"),
        }
    }

    /// When it opens on this day since 1970, in UTC: 9:00 in Tokyo, 8:00 in London and in New York.
    fn opens(self, day: i64) -> Option<i64> {
        let weekday = |day: i64| (day + 3).rem_euclid(7);
        if weekday(day) >= 5 {
            return None;
        }
        let y = Date::of(day * DAY).y;
        // The Sunday on this day or the last one before it.
        let sunday = |m, d| {
            let day = Date { y, m, d }.days();
            day - (weekday(day) + 1) % 7
        };
        let hour = match self {
            Session::Asia => 0,
            Session::Europe => 8 - (sunday(3, 31)..sunday(10, 31)).contains(&day) as i64,
            Session::America => 13 - (sunday(3, 14)..sunday(11, 7)).contains(&day) as i64,
        };
        Some(day * DAY + hour * 3600)
    }

    /// Those that are open, and the next one to open with its time.
    pub fn at(now_utc: i64) -> (Vec<Session>, Option<(Session, i64)>) {
        let day = now_utc.div_euclid(DAY);
        let all = || (day - 1..day + 5).flat_map(|d| Session::ALL.into_iter().filter_map(move |s| s.opens(d).map(|at| (s, at))));
        let open = all().filter(|(_, at)| (*at..at + 9 * 3600).contains(&now_utc)).map(|(s, _)| s).collect();
        (open, all().filter(|(_, at)| *at > now_utc).min_by_key(|(_, at)| *at))
    }
}

/// An event of high impact on the dollar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RedNews {
    pub title: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradingSnapshot {
    pub source: String,
    pub date_vn: String,
    pub updated_epoch: i64,
    pub balance: f64,
    pub equity: f64,
    pub floating: f64,
    pub net_pnl: f64,
    pub trades: u32,
    pub wins: u32,
    pub losses: u32,
    pub losing_streak: u32,
    pub daily_loss_cap: f64,
    pub open_count: usize,
    pub open_risk_usd: f64,
    pub locked_profit_usd: f64,
    pub missing_sl: bool,
    pub xau_adr: SymbolAdr,
    pub btc_adr: SymbolAdr,
    pub positions: Vec<TradingPosition>,
    pub history: Vec<f64>,
    pub red: Vec<RedNews>,
}

impl TradingSnapshot {
    pub fn parse(text: &str) -> Option<Self> {
        let s = text.strip_prefix('\u{feff}').unwrap_or(text);
        serde_json::from_str(s).ok()
    }

    pub fn is_stale(&self, now_utc: i64) -> bool {
        self.updated_epoch <= 0 || now_utc - self.updated_epoch > 180
    }

    pub fn sparkline(&self, max_points: usize) -> Vec<f32> {
        if max_points == 0 {
            return vec![];
        }
        if self.history.len() < 2 {
            return vec![0.5, 0.5];
        }
        let keep = max_points.max(2);
        let slice = if self.history.len() > keep { &self.history[self.history.len() - keep..] } else { &self.history[..] };
        let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
        for &v in slice {
            if v.is_finite() {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
        let range = max_v - min_v;
        if !range.is_finite() || range < 0.01 {
            return vec![0.5; slice.len()];
        }
        slice.iter().map(|&v| if v.is_finite() { (0.15 + ((v - min_v) / range) * 0.70) as f32 } else { 0.5 }).collect()
    }

    pub fn sl_risk_ratio(&self) -> f32 {
        if self.open_count > 0 {
            if self.missing_sl {
                1.0
            } else if self.open_risk_usd > 0.0 && self.balance > 0.0 {
                (self.open_risk_usd / self.balance).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        } else {
            (self.losing_streak as f32 / 2.0).clamp(0.0, 1.0)
        }
    }

    pub fn daily_drawdown(&self) -> (f64, f32) {
        let cap = if self.daily_loss_cap > 0.0 { self.daily_loss_cap } else { 400.0 };
        let effective = self.net_pnl + self.floating.min(0.0);
        let loss = (-effective).max(0.0);
        let ratio = (loss / cap).clamp(0.0, 1.0) as f32;
        (loss, ratio)
    }

    /// With every stop loss hit the day ends beyond the daily cap, or the balance is gone.
    pub fn risk_over(&self) -> bool {
        let cap = if self.daily_loss_cap > 0.0 { self.daily_loss_cap } else { 400.0 };
        self.open_risk_usd > 0.0 && (self.open_risk_usd - self.net_pnl.min(0.0) > cap || self.open_risk_usd >= self.balance)
    }

    /// What comes within a day. It stays for five minutes after its time.
    pub fn red_ahead(&self, now_utc: i64) -> impl Iterator<Item = &RedNews> {
        self.red.iter().filter(move |r| (now_utc - 300..=now_utc + 86_400).contains(&r.at))
    }

    pub fn change_value(&self) -> f64 {
        if self.open_count > 0 {
            self.floating
        } else {
            self.net_pnl
        }
    }
}

pub fn label(en: &'static str, vi: &'static str) -> &'static str {
    if crate::i18n::language_code().starts_with("vi") {
        vi
    } else {
        en
    }
}

pub fn width_mask(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_digit() { '8' } else { c }).collect()
}

pub fn fmt_commas(n: u64) -> String {
    let s = n.to_string();
    let len = s.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn fmt_usd_compact(v: f64) -> String {
    if !v.is_finite() {
        return "$0".into();
    }
    let rounded = v.round() as i64;
    if rounded < 0 {
        format!("-${}", fmt_commas(rounded.unsigned_abs()))
    } else {
        format!("${}", fmt_commas(rounded as u64))
    }
}

pub fn fmt_usd_signed(v: f64) -> String {
    if !v.is_finite() {
        return "$0".into();
    }
    let rounded = v.round() as i64;
    if rounded > 0 {
        format!("+${}", fmt_commas(rounded as u64))
    } else if rounded < 0 {
        format!("-${}", fmt_commas(rounded.unsigned_abs()))
    } else {
        "$0".into()
    }
}

pub fn fmt_usd_exact(v: f64, signed: bool) -> String {
    if !v.is_finite() {
        return "$0.00".into();
    }
    let cents = (v * 100.0).round() as i64;
    let abs_cents = cents.unsigned_abs();
    let whole = fmt_commas(abs_cents / 100);
    let frac = abs_cents % 100;
    if cents < 0 {
        format!("-${whole}.{frac:02}")
    } else if signed && cents > 0 {
        format!("+${whole}.{frac:02}")
    } else {
        format!("${whole}.{frac:02}")
    }
}

pub fn fmt_pct_signed(delta: f64, base: f64, decimals: usize) -> String {
    if !delta.is_finite() || !base.is_finite() || base <= 0.01 {
        return if decimals == 0 { "0%".into() } else { "0.0%".into() };
    }
    let pct = (delta / base) * 100.0;
    if decimals == 0 {
        let rounded = pct.round() as i64;
        if rounded > 0 {
            format!("+{rounded}%")
        } else if rounded < 0 {
            format!("-{}%", rounded.unsigned_abs())
        } else {
            "0%".into()
        }
    } else {
        let tenths = (pct * 10.0).round() as i64;
        let abs_t = tenths.unsigned_abs();
        let whole = abs_t / 10;
        let frac = abs_t % 10;
        if tenths < 0 {
            format!("-{whole}.{frac}%")
        } else if tenths > 0 {
            format!("+{whole}.{frac}%")
        } else {
            "0.0%".into()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradingAlert {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default)]
pub struct TradingAlertTracker {
    date_vn: String,
    bootstrapped: bool,
    fired: std::collections::HashSet<&'static str>,
    missing_sl_since: Option<i64>,
    missing_sl_warned: bool,
}

impl TradingAlertTracker {
    pub fn check(&mut self, snap: &TradingSnapshot, now_utc: i64, private: bool) -> Vec<TradingAlert> {
        if snap.updated_epoch <= 0 || snap.is_stale(now_utc) {
            return vec![];
        }
        if !snap.date_vn.is_empty() && snap.date_vn != self.date_vn {
            self.date_vn = snap.date_vn.clone();
            self.fired.clear();
            self.missing_sl_since = None;
            self.missing_sl_warned = false;
        }
        let (loss, dd_ratio) = snap.daily_drawdown();
        let cap = if snap.daily_loss_cap > 0.0 { snap.daily_loss_cap } else { 400.0 };

        if !self.bootstrapped {
            self.bootstrapped = true;
            if dd_ratio >= 1.0 {
                self.fired.insert("dd_100");
                self.fired.insert("dd_80");
            } else if dd_ratio >= 0.80 {
                self.fired.insert("dd_80");
            }
            if snap.open_count > 0 && snap.missing_sl {
                self.missing_sl_since = Some(now_utc);
            }
            return vec![];
        }

        let mut alerts = Vec::new();
        if snap.open_count > 0 && snap.missing_sl {
            let first = *self.missing_sl_since.get_or_insert(now_utc);
            if !self.missing_sl_warned && now_utc - first >= 10 {
                self.missing_sl_warned = true;
                alerts.push(TradingAlert { title: label("MISSING SL!", "THIẾU SL!").into(), body: label("Open position has no Stop Loss", "Có lệnh đang mở chưa đặt Stop Loss").into() });
            }
        } else {
            self.missing_sl_since = None;
            self.missing_sl_warned = false;
        }

        if dd_ratio >= 1.0 {
            if self.fired.insert("dd_100") {
                self.fired.insert("dd_80");
                let title = if private { label("DAILY CAP HIT", "CHẠM TRẦN NGÀY").into() } else { format!("{} -{}", label("DAILY CAP HIT", "CHẠM TRẦN NGÀY"), fmt_usd_compact(cap)) };
                alerts.push(TradingAlert { title, body: label("Stop trading today (Law 4)", "Dừng giao dịch hôm nay (Luật 4)").into() });
            }
        } else if dd_ratio >= 0.80 && self.fired.insert("dd_80") {
            let pct = (dd_ratio * 100.0).round() as u32;
            let body = if private { format!("{pct}% {}", label("of daily cap", "chốt ngày")) } else { format!("-{} / -{} ({pct}%)", fmt_usd_compact(loss), fmt_usd_compact(cap)) };
            alerts.push(TradingAlert { title: label("Daily cap warning", "Cảnh báo chốt ngày").into(), body });
        }

        alerts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_payload_and_bom() {
        let json = "\u{feff}{\"source\":\"mt5\",\"updated_epoch\":1000,\"balance\":1000.0,\"equity\":1060.0,\"floating\":60.0,\"net_pnl\":-100.0,\"open_count\":1,\"xau_adr\":{\"range\":42.4,\"adr\":57.1,\"pct\":74.3,\"closed\":false},\"btc_adr\":{\"range\":1305.5,\"adr\":1599.5,\"pct\":81.6,\"closed\":false},\"positions\":[{\"symbol\":\"XAUUSD\",\"side\":\"SELL\",\"volume\":0.05,\"sl\":3600.0,\"profit\":60.0}],\"history\":[1000.0,1060.0]}";
        let snap = TradingSnapshot::parse(json).unwrap();
        assert_eq!(snap.source, "mt5");
        assert_eq!(snap.open_count, 1);
        assert_eq!(snap.positions[0].symbol, "XAUUSD");
        assert!((snap.xau_adr.pct - 74.3).abs() < 1e-6);
        assert!((snap.btc_adr.adr - 1599.5).abs() < 1e-6);
        assert!(!snap.is_stale(1100));
        assert!(snap.is_stale(1200));
    }

    #[test]
    fn sparkline_handles_empty_flat_and_trending() {
        let mut s = TradingSnapshot::default();
        assert_eq!(s.sparkline(4), vec![0.5, 0.5]);
        s.history = vec![500.0, 500.005];
        assert_eq!(s.sparkline(4), vec![0.5, 0.5]);
        s.history = vec![100.0, 150.0, 200.0];
        let p = s.sparkline(4);
        assert_eq!(p.len(), 3);
        assert!((p[0] - 0.15).abs() < 1e-4);
        assert!((p[1] - 0.50).abs() < 1e-4);
        assert!((p[2] - 0.85).abs() < 1e-4);
        let p2 = s.sparkline(2);
        assert_eq!(p2.len(), 2);
        assert!((p2[0] - 0.15).abs() < 1e-4);
        assert!((p2[1] - 0.85).abs() < 1e-4);
    }

    #[test]
    fn width_mask_and_sl_risk_ratio() {
        assert_eq!(width_mask("$606"), "$888");
        assert_eq!(width_mask("+$1,245"), "+$8,888");
        let mut s = TradingSnapshot { open_count: 1, balance: 500.0, open_risk_usd: 250.0, ..Default::default() };
        assert!((s.sl_risk_ratio() - 0.5).abs() < 1e-5);
        s.missing_sl = true;
        assert_eq!(s.sl_risk_ratio(), 1.0);
        s.missing_sl = false;
        s.open_risk_usd = 0.0;
        assert_eq!(s.sl_risk_ratio(), 0.0);
        s.open_count = 0;
        s.losing_streak = 1;
        assert!((s.sl_risk_ratio() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn formats_usd_cleanly() {
        assert_eq!(fmt_usd_compact(531.4), "$531");
        assert_eq!(fmt_usd_compact(1245.6), "$1,246");
        assert_eq!(fmt_usd_compact(-45.2), "-$45");
        assert_eq!(fmt_usd_signed(60.6), "+$61");
        assert_eq!(fmt_usd_signed(-18.2), "-$18");
        assert_eq!(fmt_usd_signed(0.2), "$0");
        assert_eq!(fmt_usd_exact(531.01, false), "$531.01");
        assert_eq!(fmt_usd_exact(1260.62, true), "+$1,260.62");
        assert_eq!(fmt_usd_exact(-123.45, true), "-$123.45");
        assert_eq!(fmt_usd_exact(-0.001, true), "$0.00");
    }

    #[test]
    fn formats_signed_percent_cleanly() {
        assert_eq!(fmt_pct_signed(140.0, 500.0, 0), "+28%");
        assert_eq!(fmt_pct_signed(-60.0, 500.0, 0), "-12%");
        assert_eq!(fmt_pct_signed(0.1, 500.0, 0), "0%");
        assert_eq!(fmt_pct_signed(-0.1, 500.0, 0), "0%");
        assert_eq!(fmt_pct_signed(140.0, 500.0, 1), "+28.0%");
        assert_eq!(fmt_pct_signed(-110.5, 500.0, 1), "-22.1%");
        assert_eq!(fmt_pct_signed(-0.01, 500.0, 1), "0.0%");
        assert_eq!(fmt_pct_signed(50.0, 0.0, 0), "0%");
        assert_eq!(fmt_pct_signed(50.0, 0.0, 1), "0.0%");
    }

    #[test]
    fn alert_tracker_bootstraps_debounces_sl_and_fires_once_per_day() {
        let mut tracker = TradingAlertTracker::default();
        let base = TradingSnapshot {
            date_vn: "2026-12-30".into(),
            updated_epoch: 1000,
            daily_loss_cap: 400.0,
            xau_adr: SymbolAdr { range: 55.0, adr: 60.0, pct: 91.7, closed: false, net: None },
            btc_adr: SymbolAdr { range: 1000.0, adr: 1600.0, pct: 62.5, closed: false, net: None },
            open_count: 1,
            missing_sl: true,
            ..Default::default()
        };

        // First tick suppresses already-crossed ADR alert, starts missing-SL grace timer.
        assert!(tracker.check(&base, 1000, false).is_empty());
        assert!(tracker.check(&base, 1009, false).is_empty());
        let sl_alerts = tracker.check(&base, 1010, false);
        assert_eq!(sl_alerts.len(), 1);
        assert!(sl_alerts[0].title.contains("SL"));
        // Does not spam while still missing SL.
        assert!(tracker.check(&base, 1020, false).is_empty());

        // Adding SL resets the episode so removing it later warns again after 10s.
        let mut s = base.clone();
        s.missing_sl = false;
        assert!(tracker.check(&s, 1025, false).is_empty());
        s.missing_sl = true;
        assert!(tracker.check(&s, 1030, false).is_empty());
        assert_eq!(tracker.check(&s, 1040, false).len(), 1);

        // Daily cap 80% -> 100% fire once each. Streaks and the daily range are told on Telegram.
        s.missing_sl = false;
        s.net_pnl = -330.0;
        let a80 = tracker.check(&s, 1050, false);
        assert_eq!(a80.len(), 1);
        assert!(a80[0].body.contains("$330"));
        assert!(tracker.check(&s, 1055, false).is_empty());

        // Private mode hides USD figures on 100% cap alert.
        s.net_pnl = -410.0;
        s.losing_streak = 2;
        s.btc_adr = SymbolAdr { range: 1500.0, adr: 1600.0, pct: 93.8, closed: false, net: None };
        let many = tracker.check(&s, 1060, true);
        assert_eq!(many.len(), 1);
        assert!(!many[0].title.contains('$'));
        assert!(!many[0].body.contains('$'));
        assert!(tracker.check(&s, 1065, true).is_empty());

        // Private mode also masks 80% warning on a new day.
        s.date_vn = "2026-12-31".into();
        s.net_pnl = -325.0;
        s.losing_streak = 0;
        s.xau_adr.pct = 50.0;
        s.btc_adr.pct = 50.0;
        let next_day = tracker.check(&s, 1070, true);
        assert_eq!(next_day.len(), 1);
        assert!(!next_day[0].body.contains('$'));
        assert!(next_day[0].body.contains('%'));
    }

    #[test]
    fn sessions_follow_the_clocks_of_their_cities() {
        use Session::*;
        let at = |y, m, d, h: i64, min: i64| Session::at(Date { y, m, d }.days() * DAY + h * 3600 + min * 60);
        let utc = |y, m, d, h: i64| Date { y, m, d }.days() * DAY + h * 3600;
        assert_eq!(at(2026, 12, 30, 12, 7), (vec![Europe], Some((America, utc(2026, 12, 30, 13)))));
        assert_eq!(at(2026, 12, 30, 8, 30).0, [Asia, Europe]);
        assert_eq!(at(2026, 12, 30, 13, 0).0, [Europe, America]);
        assert_eq!(at(2026, 12, 30, 22, 30), (vec![], Some((Asia, utc(2026, 12, 31, 0)))));
        // In summer London and New York are an hour earlier; for three weeks in March only New York is.
        assert_eq!(at(2026, 7, 1, 6, 0).1, Some((Europe, utc(2026, 7, 1, 7))));
        assert_eq!(at(2026, 7, 1, 12, 0).0, [Europe, America]);
        assert_eq!(at(2026, 3, 16, 6, 0).1, Some((Europe, utc(2026, 3, 16, 8))));
        assert_eq!(at(2026, 3, 16, 12, 0).0, [Europe, America]);
        assert_eq!(at(2026, 11, 2, 12, 30).0, [Europe]);
        // The weekend.
        assert_eq!(at(2027, 1, 2, 10, 0), (vec![], Some((Asia, utc(2027, 1, 4, 0)))));
        assert_eq!(at(2027, 1, 1, 21, 0), (vec![America], Some((Asia, utc(2027, 1, 4, 0)))));
    }

    #[test]
    fn risk_is_over_beyond_the_cap_or_the_balance() {
        let s = |risk, net, balance| TradingSnapshot { open_risk_usd: risk, net_pnl: net, balance, daily_loss_cap: 400.0, ..Default::default() }.risk_over();
        assert!(s(450.0, 0.0, 5000.0));
        assert!(s(350.0, -100.0, 5000.0), "with what is lost already");
        assert!(!s(350.0, 200.0, 5000.0), "a gain does not raise the cap");
        assert!(s(120.0, 0.0, 100.0));
        assert!(!s(0.0, -500.0, 0.0), "nothing is open");
    }

    #[test]
    fn red_news_leaves_after_its_time() {
        let at = |at| RedNews { title: "FOMC".into(), at };
        let s = TradingSnapshot { red: vec![at(1000), at(90_000), at(200_000)], ..Default::default() };
        let seen = |now| s.red_ahead(now).map(|r| r.at).collect::<Vec<_>>();
        assert_eq!(seen(900), [1000]);
        assert_eq!(seen(1300), [1000]);
        assert!(seen(1301).is_empty(), "the next one is more than a day away");
        assert_eq!(seen(89_000), [90_000]);
    }

    #[test]
    fn daily_drawdown_counts_negative_floating_only() {
        let mut s = TradingSnapshot { net_pnl: -100.0, floating: 60.0, daily_loss_cap: 0.0, ..Default::default() };
        let (loss, ratio) = s.daily_drawdown();
        assert!((loss - 100.0).abs() < 1e-6);
        assert!((ratio - (100.0 / 400.0) as f32).abs() < 1e-5);
        s.floating = -50.0;
        let (loss2, ratio2) = s.daily_drawdown();
        assert!((loss2 - 150.0).abs() < 1e-6);
        assert!((ratio2 - (150.0 / 400.0) as f32).abs() < 1e-5);
        s.net_pnl = 50.0;
        s.floating = 10.0;
        assert_eq!(s.daily_drawdown(), (0.0, 0.0));
    }
}
