//! Lock-free Prometheus metrics collector and text exposition renderer for `davbay`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::RwLock;

/// Thread-safe Prometheus metrics registry exposed at `GET /metrics`.
#[derive(Debug, Default)]
pub struct DavMetrics {
    http_requests: RwLock<BTreeMap<(String, u16), u64>>,
    active_locks: AtomicI64,
    calendar_items: AtomicI64,
    addressbook_items: AtomicI64,
    scheduling_deliveries: AtomicU64,
    auth_failures: AtomicU64,
}

impl DavMetrics {
    /// Create a fresh zeroed metrics registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a completed HTTP/DAV request by method and status code.
    pub fn record_http_request(&self, method: &str, status: u16) {
        if let Ok(mut map) = self.http_requests.write() {
            let entry = map.entry((method.to_owned(), status)).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    /// Increment active WebDAV lock gauge.
    pub fn inc_active_locks(&self) {
        self.active_locks.fetch_add(1, Ordering::Relaxed);
    }

    /// Decrement active WebDAV lock gauge (clamped at 0).
    pub fn dec_active_locks(&self) {
        let mut cur = self.active_locks.load(Ordering::Relaxed);
        while let Err(next) = self.active_locks.compare_exchange_weak(
            cur,
            cur.saturating_sub(1).max(0),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            cur = next;
        }
    }

    /// Increment calendar items gauge on object creation.
    pub fn inc_calendar_items(&self) {
        self.calendar_items.fetch_add(1, Ordering::Relaxed);
    }

    /// Decrement calendar items gauge on object deletion (clamped at 0).
    pub fn dec_calendar_items(&self) {
        let mut cur = self.calendar_items.load(Ordering::Relaxed);
        while let Err(next) = self.calendar_items.compare_exchange_weak(
            cur,
            cur.saturating_sub(1).max(0),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            cur = next;
        }
    }

    /// Increment addressbook items gauge on object creation.
    pub fn inc_addressbook_items(&self) {
        self.addressbook_items.fetch_add(1, Ordering::Relaxed);
    }

    /// Decrement addressbook items gauge on object deletion (clamped at 0).
    pub fn dec_addressbook_items(&self) {
        let mut cur = self.addressbook_items.load(Ordering::Relaxed);
        while let Err(next) = self.addressbook_items.compare_exchange_weak(
            cur,
            cur.saturating_sub(1).max(0),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            cur = next;
        }
    }

    /// Increment RFC 6638 / iMIP scheduling deliveries counter.
    pub fn inc_scheduling_deliveries(&self) {
        self.scheduling_deliveries.fetch_add(1, Ordering::Relaxed);
    }

    /// Increment authentication failures counter.
    pub fn inc_auth_failures(&self) {
        self.auth_failures.fetch_add(1, Ordering::Relaxed);
    }

    /// Render all metrics in Prometheus text exposition format (version 0.0.4).
    pub fn render_prometheus(&self) -> String {
        let mut out = String::with_capacity(1024);

        out.push_str("# HELP davbay_http_requests_total Total HTTP/WebDAV requests processed by method and status code.
");
        out.push_str(
            "# TYPE davbay_http_requests_total counter
",
        );
        if let Ok(map) = self.http_requests.read() {
            for ((method, status), count) in map.iter() {
                let escaped_method = method.replace('\\', "\\\\").replace('"', "\\\"");
                let _ = writeln!(
                    out,
                    "davbay_http_requests_total{{method=\"{escaped_method}\",status=\"{status}\"}} {count}"
                );
            }
        }

        out.push_str(
            "# HELP davbay_active_locks Current number of active WebDAV locks.
",
        );
        out.push_str(
            "# TYPE davbay_active_locks gauge
",
        );
        let _ = writeln!(
            out,
            "davbay_active_locks {}",
            self.active_locks.load(Ordering::Relaxed)
        );

        out.push_str("# HELP davbay_calendar_items Current number of CalDAV calendar objects created since start.
");
        out.push_str(
            "# TYPE davbay_calendar_items gauge
",
        );
        let _ = writeln!(
            out,
            "davbay_calendar_items {}",
            self.calendar_items.load(Ordering::Relaxed)
        );

        out.push_str("# HELP davbay_addressbook_items Current number of CardDAV contact objects created since start.
");
        out.push_str(
            "# TYPE davbay_addressbook_items gauge
",
        );
        let _ = writeln!(
            out,
            "davbay_addressbook_items {}",
            self.addressbook_items.load(Ordering::Relaxed)
        );

        out.push_str("# HELP davbay_scheduling_deliveries_total Total RFC 6638 inbox and iMIP scheduling deliveries.
");
        out.push_str(
            "# TYPE davbay_scheduling_deliveries_total counter
",
        );
        let _ = writeln!(
            out,
            "davbay_scheduling_deliveries_total {}",
            self.scheduling_deliveries.load(Ordering::Relaxed)
        );

        out.push_str(
            "# HELP davbay_auth_failures_total Total failed authentication attempts.
",
        );
        out.push_str(
            "# TYPE davbay_auth_failures_total counter
",
        );
        let _ = writeln!(
            out,
            "davbay_auth_failures_total {}",
            self.auth_failures.load(Ordering::Relaxed)
        );

        out
    }
}
