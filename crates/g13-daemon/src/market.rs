//! Custom Market Ticker (Stocks, Gold, FX, Crypto) using zero-dependency `winhttp.dll`.
//! Fetches live quotes via Yahoo Finance v8 public chart JSON API (free, no API key):
//!   e.g. "GC=F" (黄金), "USDCNY=X" (美元/人民币), "000001.SS" (上证), "NVDA", "AAPL", "0700.HK", "BTC-USD".

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::weather::{url_encode, winhttp_get};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketSymbolConfig {
    pub symbol: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_market_refresh_mins")]
    pub refresh_mins: u64,
    #[serde(default = "default_market_symbols")]
    pub symbols: Vec<MarketSymbolConfig>,
}

fn default_true() -> bool {
    true
}
fn default_market_refresh_mins() -> u64 {
    3
}
pub fn default_market_symbols() -> Vec<MarketSymbolConfig> {
    vec![
        MarketSymbolConfig {
            symbol: "GC=F".into(),
            label: "黄金".into(),
        },
        MarketSymbolConfig {
            symbol: "USDCNY=X".into(),
            label: "美元汇率".into(),
        },
        MarketSymbolConfig {
            symbol: "000001.SS".into(),
            label: "上证指数".into(),
        },
        MarketSymbolConfig {
            symbol: "399001.SZ".into(),
            label: "深证成指".into(),
        },
        MarketSymbolConfig {
            symbol: "^GSPC".into(),
            label: "标普500".into(),
        },
        MarketSymbolConfig {
            symbol: "^IXIC".into(),
            label: "纳斯达克".into(),
        },
        MarketSymbolConfig {
            symbol: "^HSI".into(),
            label: "恒生指数".into(),
        },
    ]
}

impl Default for MarketConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            refresh_mins: default_market_refresh_mins(),
            symbols: default_market_symbols(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct QuoteItem {
    pub symbol: String,
    pub label: String,
    pub price: f64,
    pub change_pct: f64,
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MarketSnapshot {
    pub quotes: Vec<QuoteItem>,
    pub updated_at: String,
    pub last_error: Option<String>,
}

pub struct MarketShared {
    pub config: Mutex<MarketConfig>,
    pub snapshot: Mutex<MarketSnapshot>,
    pub refresh_now: AtomicBool,
}

impl MarketShared {
    pub fn new(cfg: MarketConfig) -> Self {
        Self {
            config: Mutex::new(cfg),
            snapshot: Mutex::new(MarketSnapshot::default()),
            refresh_now: AtomicBool::new(true),
        }
    }

    pub fn update_config(&self, cfg: MarketConfig) {
        *self.config.lock().unwrap() = cfg;
        self.refresh_now.store(true, Ordering::SeqCst);
    }

    pub fn trigger_refresh(&self) {
        self.refresh_now.store(true, Ordering::SeqCst);
    }
}

pub fn spawn_market_worker(shared: Arc<MarketShared>) {
    thread::spawn(move || {
        let mut last_fetch: Option<Instant> = None;
        loop {
            let forced = shared.refresh_now.swap(false, Ordering::SeqCst);
            let cfg = shared.config.lock().unwrap().clone();
            let interval = Duration::from_secs((cfg.refresh_mins.max(1)) * 60);
            let due = last_fetch.map(|t| t.elapsed() >= interval).unwrap_or(true);

            if cfg.enabled && !cfg.symbols.is_empty() && (forced || due) {
                let mut quotes = Vec::with_capacity(cfg.symbols.len());
                let mut any_ok = false;
                let mut last_err = None;

                for item in &cfg.symbols {
                    match fetch_yahoo_quote(&item.symbol, &item.label) {
                        Ok(q) => {
                            any_ok = true;
                            quotes.push(q);
                        }
                        Err(e) => {
                            last_err = Some(e);
                            quotes.push(QuoteItem {
                                symbol: item.symbol.clone(),
                                label: item.label.clone(),
                                price: 0.0,
                                change_pct: 0.0,
                                ok: false,
                            });
                        }
                    }
                }

                let now_str = crate::calendar::LocalDateTime::now_with_offset(None).time_ascii();
                if any_ok {
                    info!("Market quotes updated ({} items)", quotes.len());
                } else if let Some(ref e) = last_err {
                    warn!("Market fetch failed: {e}");
                }

                *shared.snapshot.lock().unwrap() = MarketSnapshot {
                    quotes,
                    updated_at: now_str,
                    last_error: if any_ok { None } else { last_err },
                };
                last_fetch = Some(Instant::now());
            }
            thread::sleep(Duration::from_millis(600));
        }
    });
}

fn fetch_yahoo_quote(symbol: &str, label: &str) -> Result<QuoteItem, String> {
    let enc = url_encode(symbol.trim());
    let path = format!("/v8/finance/chart/{enc}?interval=1d&range=2d");
    let body = winhttp_get("query1.finance.yahoo.com", &path)
        .or_else(|_| winhttp_get("query2.finance.yahoo.com", &path))?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;

    let meta = v
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(|r| r.get(0))
        .and_then(|r0| r0.get("meta"))
        .ok_or("missing chart meta")?;

    let price = meta
        .get("regularMarketPrice")
        .and_then(|x| x.as_f64())
        .ok_or("missing regularMarketPrice")?;
    let prev = meta
        .get("chartPreviousClose")
        .or_else(|| meta.get("previousClose"))
        .and_then(|x| x.as_f64())
        .unwrap_or(price);

    let change_pct = if prev.abs() > 1e-9 {
        ((price - prev) / prev) * 100.0
    } else {
        0.0
    };

    Ok(QuoteItem {
        symbol: symbol.to_string(),
        label: if label.trim().is_empty() {
            symbol.to_string()
        } else {
            label.to_string()
        },
        price,
        change_pct,
        ok: true,
    })
}
