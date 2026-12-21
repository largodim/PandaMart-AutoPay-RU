//! Isolated multi-species visit. Never writes the trial animal to the save.
use super::{POSTS, Staff};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

static IDS: LazyLock<Vec<usize>> = LazyLock::new(|| {
    if super::super::switch("LARP_PET_AUDIT").as_deref() != Some("1") {
        return Vec::new();
    }
    super::super::switch("LARP_PET_TRIAL")
        .unwrap_or_default()
        .split(',')
        .filter_map(|v| v.parse().ok())
        .filter(|&id| (4..crate::shoppets::COUNT).contains(&id))
        .take(64)
        .collect()
});
#[derive(Default)]
struct Trial {
    entered: Option<Instant>,
    index: Option<usize>,
    placed: bool,
    peers: usize,
    bad: bool,
    interior: bool,
}
static RUN: LazyLock<Mutex<Trial>> = LazyLock::new(|| Mutex::new(Trial::default()));

pub(super) fn choice(home: Option<u32>, selected: &mut [Option<usize>; 5]) {
    if IDS.is_empty() || home != Some(crate::shopentry::STAR_POINT) {
        return;
    }
    let mut t = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let elapsed = t
        .entered
        .get_or_insert_with(Instant::now)
        .elapsed()
        .as_millis();
    selected[4] = elapsed
        .checked_sub(5000)
        .and_then(|ms| IDS.get((ms / 9000) as usize))
        .copied();
}

pub(super) fn record(staff: &[Staff], choice: Option<usize>, released: bool) {
    if IDS.is_empty() {
        return;
    }
    let mut t = RUN.lock().unwrap_or_else(|e| e.into_inner());
    if t.index != choice {
        if let Some(id) = t.index {
            tracing::info!(
                "pet trial: id={id} placed={} peers={} unsafe={} interior={} released={released}",
                t.placed,
                t.peers,
                t.bad,
                t.interior
            );
        }
        *t = Trial {
            entered: t.entered,
            index: choice,
            ..Trial::default()
        };
        if let Some(id) = choice {
            tracing::info!("pet trial: id={id} start");
        }
    }
    if let Some(id) = choice {
        let mut peers = 0;
        for st in staff {
            if !POSTS[st.post].is_pet() {
                continue;
            }
            t.bad |= st.failed;
            if st.entity == [0; 2] || !st.set_up {
                continue;
            }
            if st.variant == Some(id) {
                t.placed = true;
                t.interior |= st.same_room;
            } else if st.same_room {
                peers += 1;
            }
        }
        t.peers = t.peers.max(peers);
    }
}
