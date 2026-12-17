use super::*;

const BUDGET: Duration = Duration::from_secs(8);
const RESULTS: usize = 6;

#[derive(Debug, Serialize)]
pub struct Listing {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
}

fn label(value: &Value) -> Option<String> {
    let label = value.as_str()?.trim();
    (!label.is_empty() && !label.contains(char::is_control))
        .then(|| label.chars().take(100).collect())
}

fn listings(value: &Value, query: &str) -> Option<Vec<Listing>> {
    let mut rows = Vec::new();
    for quote in value["quotes"].as_array()?.iter().take(12) {
        if !matches!(
            quote["quoteType"].as_str(),
            Some("EQUITY" | "ETF" | "INDEX")
        ) {
            continue;
        }
        let Some(symbol) = quote["symbol"]
            .as_str()
            .and_then(|s| normalize_symbol(HomeWidget::Stocks, s))
        else {
            continue;
        };
        if rows.iter().any(|r: &Listing| r.symbol == symbol) {
            continue;
        }
        let name = label(&quote["shortname"])
            .or_else(|| label(&quote["longname"]))
            .unwrap_or_default();
        let exchange = label(&quote["exchDisp"])
            .or_else(|| label(&quote["exchange"]))
            .unwrap_or_default();
        rows.push(Listing {
            symbol,
            name,
            exchange,
        });
    }
    // Yahoo can rank a related index above the requested one. Keep provider
    // order for all other listings and apply the display limit last.
    if let Some(exact) = normalize_symbol(HomeWidget::Stocks, query) {
        rows.sort_by_key(|row| row.symbol != exact);
    }
    rows.truncate(RESULTS);
    Some(rows)
}

pub fn valid(query: &str) -> bool {
    !query.trim().is_empty()
        && query.chars().count() <= crate::model::INPUT_NAME_LIMIT
        && !query.contains(char::is_control)
}

type Reply = Option<Vec<Listing>>;

struct Job {
    query: String,
    deadline: Instant,
    reply: mpsc::SyncSender<Reply>,
    owner: std::sync::Weak<()>,
}

// Each request has a private reply channel. Dropping it cancels queued work
// and keeps an in-flight reply out of any newer query or another widget.
struct Pending {
    deadline: Instant,
    receiver: mpsc::Receiver<Reply>,
    _owner: Arc<()>,
}

#[derive(Clone)]
pub struct SearchClient(mpsc::SyncSender<Job>);
impl SearchClient {
    pub(super) fn new(origin: Option<&str>) -> Result<Self, String> {
        let endpoint = format!(
            "{}/v1/finance/search",
            origin.unwrap_or("https://query1.finance.yahoo.com")
        );
        let (sender, jobs) = mpsc::sync_channel::<Job>(4);
        thread::Builder::new()
            .name("stock-search".into())
            .spawn(move || {
                let agent = ureq::Agent::config_builder()
                    .max_redirects(0)
                    .proxy(None)
                    .build()
                    .new_agent();
                while let Ok(job) = jobs.recv() {
                    if job.owner.strong_count() == 0 {
                        continue;
                    }
                    let remaining = job.deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        continue;
                    }
                    let result = request_json(&agent, &endpoint, Some(&job.query), remaining)
                        .and_then(|v| listings(&v, &job.query));
                    let _ = job.reply.send(result);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self(sender))
    }
    fn begin(&self, query: &str) -> Option<Pending> {
        if !valid(query) {
            return None;
        }
        let raw = query.trim();
        let query = normalize_symbol(HomeWidget::Stocks, raw)
            .filter(|s| !s.eq_ignore_ascii_case(raw))
            .unwrap_or_else(|| raw.to_owned());
        let (reply, receiver) = mpsc::sync_channel(1);
        let owner = Arc::new(());
        let deadline = Instant::now() + BUDGET;
        self.0
            .try_send(Job {
                query,
                deadline,
                reply,
                owner: Arc::downgrade(&owner),
            })
            .ok()?;
        Some(Pending {
            deadline,
            receiver,
            _owner: owner,
        })
    }
    // Only the paired-device HTTP connection thread may wait here.
    pub fn lookup(&self, query: &str) -> Reply {
        let job = self.begin(query)?;
        job.receiver
            .recv_timeout(job.deadline.saturating_duration_since(Instant::now()))
            .ok()?
    }
}

#[derive(Default)]
pub struct StockSearch {
    pub query: String,
    pub results: Vec<Listing>,
    pub searching: bool,
    pub failed: bool,
    pending: Option<Pending>,
}
impl StockSearch {
    pub fn submit(&mut self, query: String) {
        *self = Self {
            searching: !query.trim().is_empty(),
            query: query.trim().to_owned(),
            ..Default::default()
        };
    }
    pub fn tick(&mut self, client: Option<&SearchClient>) -> bool {
        if !self.searching {
            return false;
        }
        if self.pending.is_none() {
            self.pending = client.and_then(|client| client.begin(&self.query));
        }
        let reply = if let Some(job) = &self.pending {
            match job.receiver.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) if Instant::now() < job.deadline => return false,
                Err(_) => None,
            }
        } else {
            None
        };
        self.pending = None;
        self.searching = false;
        self.failed = reply.is_none();
        self.results = reply.unwrap_or_default();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn search_filters_and_bounds_listings_before_selection() {
        let reply = json!({"quotes":[
            {"symbol":"BTC-USD","quoteType":"CRYPTOCURRENCY"},
            {"symbol":"../unsafe","quoteType":"EQUITY"},
            {"symbol":"BRK.B","quoteType":"EQUITY","shortname":"Berkshire","exchDisp":"NYSE"},
            {"symbol":"BRK-B","quoteType":"EQUITY"},
            {"symbol":"SAP.DE","quoteType":"ETF","shortname":"bad\nname","longname":"SAP","exchange":"GER"},
            {"symbol":"^GSPC","quoteType":"INDEX","longname":"X".repeat(256)},
            {"symbol":"A","quoteType":"EQUITY"},{"symbol":"B","quoteType":"EQUITY"},
            {"symbol":"C","quoteType":"EQUITY"},{"symbol":"D","quoteType":"EQUITY"}
        ]});
        let rows = listings(&reply, "company name").unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| row.symbol.as_str())
                .collect::<Vec<_>>(),
            ["BRK-B", "SAP.DE", "^GSPC", "A", "B", "C"]
        );
        assert_eq!(rows[0].exchange, "NYSE");
        assert_eq!(rows[1].name, "SAP");
        assert_eq!(rows[2].name.len(), 100);
        assert!(listings(&json!({"quotes":[]}), "A").unwrap().is_empty());
        assert!(listings(&json!({}), "A").is_none());
        for query in ["  ", "a\nb", &"x".repeat(41)] {
            assert!(!valid(query));
        }
        assert!(valid("A"));
    }

    #[test]
    fn exact_stock_symbol_precedes_similar_results_even_after_the_sixth_listing() {
        let symbols = [
            "^STOXX50E",
            "^STOXX50E",
            "A",
            "B",
            "C",
            "D",
            "E",
            "F",
            "G",
            "H",
            "I",
            "^STOXX",
        ];
        let quotes = symbols.map(|s| json!({"quoteType":"INDEX","symbol":s}));
        let reply = json!({"quotes":quotes});
        for query in ["SXXP", "^stoxx"] {
            let rows = listings(&reply, query).unwrap();
            assert_eq!(
                rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
                ["^STOXX", "^STOXX50E", "A", "B", "C", "D"]
            );
        }
    }

    #[test]
    fn cancellation_timeout_and_failure_do_not_replace_new_results() {
        let (sender, jobs) = mpsc::sync_channel(1);
        let client = SearchClient(sender);
        let mut search = StockSearch::default();
        search.submit("brk.b".into());
        assert!(!search.tick(Some(&client)));
        let old = jobs.try_recv().unwrap();
        assert_eq!(old.query, "BRK-B");
        search.submit("SXXP".into());
        assert_eq!(old.owner.strong_count(), 0);
        assert!(old.reply.send(Some(vec![])).is_err());
        assert!(!search.tick(Some(&client)));
        let hung = jobs.try_recv().unwrap();
        assert_eq!(hung.query, "^STOXX");
        search.pending.as_mut().unwrap().deadline = Instant::now();
        assert!(search.tick(Some(&client)));
        assert!(search.failed);
        assert!(hung.reply.send(Some(vec![])).is_err());
        for reply in [None, Some(vec![]), None, Some(vec![])] {
            search.submit("Apple".into());
            assert!(!search.tick(Some(&client)));
            let failed = reply.is_none();
            jobs.try_recv().unwrap().reply.send(reply).unwrap();
            assert!(search.tick(Some(&client)));
            assert_eq!(search.failed, failed);
            assert!(!search.searching);
        }
        drop(jobs);
        search.submit("retry".into());
        assert!(search.tick(Some(&client)));
        assert!(search.failed);
    }
}
