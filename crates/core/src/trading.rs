//! Live trading account snapshot written by `smooth_trading_feed.py`.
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
            if snap.losing_streak >= 2 {
                self.fired.insert("streak_2");
            }
            if !snap.xau_adr.closed && snap.xau_adr.adr > 0.0 && snap.xau_adr.pct >= 90.0 {
                self.fired.insert("xau_adr_90");
            }
            if snap.btc_adr.adr > 0.0 && snap.btc_adr.pct >= 90.0 {
                self.fired.insert("btc_adr_90");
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

        if snap.losing_streak >= 2 && self.fired.insert("streak_2") {
            alerts.push(TradingAlert {
                title: label("2 losses in a row", "Thua 2 lệnh liên tiếp").into(), body: label("Stop trading today (Law 4)", "Nghỉ giao dịch hôm nay (Luật 4)").into()
            });
        }

        if !snap.xau_adr.closed && snap.xau_adr.adr > 0.0 && snap.xau_adr.pct >= 90.0 && self.fired.insert("xau_adr_90") {
            alerts.push(TradingAlert {
                title: format!("{} {}% ADR", label("Gold", "Vàng vượt"), snap.xau_adr.pct.round() as u32),
                body: format!(
                    "{} / {} · {}",
                    fmt_commas(snap.xau_adr.range.round().max(0.0) as u64),
                    fmt_commas(snap.xau_adr.adr.round().max(0.0) as u64),
                    label("Daily range exhausted", "Hết biên độ ngày, tránh đuổi")
                ),
            });
        }

        if snap.btc_adr.adr > 0.0 && snap.btc_adr.pct >= 90.0 && self.fired.insert("btc_adr_90") {
            alerts.push(TradingAlert {
                title: format!("BTC {}% ADR", snap.btc_adr.pct.round() as u32),
                body: format!(
                    "{} / {} · {}",
                    fmt_commas(snap.btc_adr.range.round().max(0.0) as u64),
                    fmt_commas(snap.btc_adr.adr.round().max(0.0) as u64),
                    label("Daily range exhausted", "Hết biên độ ngày, tránh đuổi")
                ),
            });
        }

        alerts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_payload_and_bom() {
        let json = "\u{feff}{\"source\":\"mt5\",\"updated_epoch\":1000,\"balance\":470.39,\"equity\":535.07,\"floating\":64.68,\"net_pnl\":-104.19,\"open_count\":1,\"xau_adr\":{\"range\":42.4,\"adr\":57.1,\"pct\":74.3,\"closed\":false},\"btc_adr\":{\"range\":1305.5,\"adr\":1599.5,\"pct\":81.6,\"closed\":false},\"positions\":[{\"symbol\":\"XAUUSD\",\"side\":\"SELL\",\"volume\":0.05,\"sl\":3589.3,\"profit\":73.53}],\"history\":[500.0,535.07]}";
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
        assert_eq!(fmt_usd_exact(-104.19, true), "-$104.19");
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
            xau_adr: SymbolAdr { range: 55.0, adr: 60.0, pct: 91.7, closed: false },
            btc_adr: SymbolAdr { range: 1000.0, adr: 1600.0, pct: 62.5, closed: false },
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

        // Daily cap 80% -> 100%, streak >= 2, BTC ADR >= 90% fire once each.
        s.missing_sl = false;
        s.net_pnl = -330.0;
        let a80 = tracker.check(&s, 1050, false);
        assert_eq!(a80.len(), 1);
        assert!(a80[0].body.contains("$330"));
        assert!(tracker.check(&s, 1055, false).is_empty());

        // Private mode hides USD figures on 100% cap alert.
        s.net_pnl = -410.0;
        s.losing_streak = 2;
        s.btc_adr = SymbolAdr { range: 1500.0, adr: 1600.0, pct: 93.8, closed: false };
        let many = tracker.check(&s, 1060, true);
        assert_eq!(many.len(), 3);
        assert!(!many[0].title.contains('$'));
        assert!(!many[0].body.contains('$'));
        assert!(many[2].title.contains("BTC"));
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
    fn daily_drawdown_counts_negative_floating_only() {
        let mut s = TradingSnapshot { net_pnl: -104.19, floating: 64.68, daily_loss_cap: 0.0, ..Default::default() };
        let (loss, ratio) = s.daily_drawdown();
        assert!((loss - 104.19).abs() < 1e-6);
        assert!((ratio - (104.19 / 400.0) as f32).abs() < 1e-5);
        s.floating = -50.0;
        let (loss2, ratio2) = s.daily_drawdown();
        assert!((loss2 - 154.19).abs() < 1e-6);
        assert!((ratio2 - (154.19 / 400.0) as f32).abs() < 1e-5);
        s.net_pnl = 50.0;
        s.floating = 10.0;
        assert_eq!(s.daily_drawdown(), (0.0, 0.0));
    }
}
