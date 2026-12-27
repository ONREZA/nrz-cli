//! Per-connection counters. Never serialize an address or correlate paths across attempts.
use super::*;
use futures_util::{FutureExt, StreamExt};
use iroh::{
    TransportAddr,
    endpoint::{PathEvent, PathEventStream, PathId, PathStats},
};

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PathTotals {
    pub(super) switched: u32,
    pub(super) to_direct: u32,
    pub(super) to_relay: u32,
    pub(super) incomplete: bool,
    pub(super) relay_selected: bool,
    pub(super) direct_selected: bool,
    ipv4: bool,
    ipv6: bool,
    direct: Traffic,
    relay: Traffic,
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Traffic {
    tx: u64,
    rx: u64,
    lost_packets: u64,
    max_rtt_ms: u64,
}

impl PathTotals {
    fn record(&mut self, addr: &TransportAddr, stats: &PathStats) {
        let totals = match addr {
            TransportAddr::Ip(ip) => {
                self.ipv4 |= ip.is_ipv4();
                self.ipv6 |= ip.is_ipv6();
                &mut self.direct
            }
            TransportAddr::Relay(_) => &mut self.relay,
            _ => return,
        };
        totals.tx = totals.tx.saturating_add(stats.udp_tx.bytes);
        totals.rx = totals.rx.saturating_add(stats.udp_rx.bytes);
        totals.lost_packets = totals.lost_packets.saturating_add(stats.lost_packets);
        totals.max_rtt_ms = totals
            .max_rtt_ms
            .max(stats.rtt.as_millis().min(86_400_000) as u64);
    }

    fn select(&mut self, previous: &mut Option<(PathId, bool)>, id: PathId, relay: bool) {
        self.relay_selected |= relay;
        self.direct_selected |= !relay;
        if let Some((old_id, old_relay)) = previous.replace((id, relay))
            && old_id != id
        {
            self.switched += 1;
            self.to_direct += u32::from(old_relay && !relay);
            self.to_relay += u32::from(!old_relay && relay);
        }
    }
}

pub(crate) struct PathObservation {
    observer: TransportObservation,
    events: PathEventStream,
    first: Option<(PathId, bool)>,
}

impl TransportObservation {
    pub(crate) fn watch(&self, conn: &Connection) -> PathObservation {
        let events = conn.path_events();
        let first = conn
            .paths()
            .iter()
            .find(|p| p.is_selected())
            .map(|p| (p.id(), p.is_relay()));
        PathObservation {
            observer: self.clone(),
            events,
            first,
        }
    }
}

impl PathObservation {
    // Drain the bounded Iroh event buffer before releasing each connection, even
    // on timeout. A slow observer may lose events, never delay the publication.
    pub(crate) fn finish(&mut self, conn: &Connection) {
        self.observer.update(|o| {
            let paths = &mut o.paths;
            let mut selected = None;
            if let Some((id, relay)) = self.first {
                paths.select(&mut selected, id, relay);
            }
            // Iroh retains the path list after endpoint close. A final Closed
            // event supersedes the same path's snapshot, never adds to it.
            let snapshot = conn.paths();
            let mut closed = std::collections::BTreeSet::new();
            while let Some(Some(event)) = self.events.next().now_or_never() {
                match event {
                    PathEvent::Selected {
                        id, remote_addr, ..
                    } => paths.select(&mut selected, id, remote_addr.is_relay()),
                    PathEvent::Closed {
                        id,
                        remote_addr,
                        last_stats,
                        ..
                    } if closed.insert(id) => paths.record(&remote_addr, &last_stats),
                    PathEvent::Lagged { .. } => {
                        paths.incomplete = true;
                        selected = None;
                    }
                    _ => {}
                }
            }
            for path in snapshot.iter() {
                if path.is_selected() {
                    paths.select(&mut selected, path.id(), path.is_relay());
                    o.last_path = Some(if path.is_relay() { "relay" } else { "direct" });
                }
                if !closed.contains(&path.id()) {
                    paths.record(path.remote_addr(), &path.stats());
                }
            }
        });
    }
}
