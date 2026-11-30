#![forbid(unsafe_code)]
//! Card mutation locks and project fences between Execute dispatch and governing product edits.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock, Weak};

use legion_orchestrator::Orchestrator;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard, OwnedRwLockWriteGuard, RwLock};

type CardLockMap = HashMap<(usize, String), Weak<AsyncMutex<()>>>;

fn card_lock_registry() -> &'static StdMutex<CardLockMap> {
    static REGISTRY: OnceLock<StdMutex<CardLockMap>> = OnceLock::new();
    REGISTRY.get_or_init(|| StdMutex::new(HashMap::new()))
}

pub(crate) struct CardLockGuard {
    key: (usize, String),
    guard: Option<OwnedMutexGuard<()>>,
    mutex: Option<Arc<AsyncMutex<()>>>,
}

impl Drop for CardLockGuard {
    fn drop(&mut self) {
        drop(self.guard.take());
        drop(self.mutex.take());
        let mut map = card_lock_registry()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map
            .get(&self.key)
            .is_some_and(|weak| weak.strong_count() == 0)
        {
            map.remove(&self.key);
        }
    }
}

pub(crate) async fn acquire_card_lock(
    orchestrator: &Arc<Orchestrator>,
    card_id: &str,
) -> CardLockGuard {
    acquire_card_lock_ref(orchestrator.as_ref(), card_id).await
}
pub(crate) async fn acquire_card_lock_ref(
    orchestrator: &Orchestrator,
    card_id: &str,
) -> CardLockGuard {
    let key = (
        std::ptr::from_ref(orchestrator) as usize,
        card_id.to_owned(),
    );
    let mutex = {
        let mut map = card_lock_registry()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = map.get(&key).and_then(Weak::upgrade) {
            existing
        } else {
            let created = Arc::new(AsyncMutex::new(()));
            map.insert(key.clone(), Arc::downgrade(&created));
            created
        }
    };
    let guard = Arc::clone(&mutex).lock_owned().await;
    CardLockGuard {
        key,
        guard: Some(guard),
        mutex: Some(mutex),
    }
}

pub(crate) fn card_mutation_in_progress(orchestrator: &Arc<Orchestrator>, card_id: &str) -> bool {
    let key = (Arc::as_ptr(orchestrator) as usize, card_id.to_owned());
    let map = card_lock_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.get(&key)
        .and_then(Weak::upgrade)
        .is_some_and(|mutex| mutex.try_lock().is_err())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum DispatchScope {
    Project,
    Checkout,
    ObjectiveIntegration,
}

type DispatchKey = (usize, DispatchScope, String);
type ProjectDispatchMap = HashMap<DispatchKey, Weak<RwLock<()>>>;

fn project_dispatch_registry() -> &'static StdMutex<ProjectDispatchMap> {
    static REGISTRY: OnceLock<StdMutex<ProjectDispatchMap>> = OnceLock::new();
    REGISTRY.get_or_init(|| StdMutex::new(HashMap::new()))
}

pub(crate) struct ProjectDispatchGuard<Permit> {
    key: DispatchKey,
    permit: Option<Permit>,
    lock: Option<Arc<RwLock<()>>>,
}

impl<Permit> Drop for ProjectDispatchGuard<Permit> {
    fn drop(&mut self) {
        drop(self.permit.take());
        drop(self.lock.take());
        let mut registry = project_dispatch_registry()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if registry
            .get(&self.key)
            .is_some_and(|weak| weak.strong_count() == 0)
        {
            registry.remove(&self.key);
        }
    }
}

fn project_dispatch_lock(
    orchestrator: &Arc<Orchestrator>,
    scope: DispatchScope,
    id: &str,
) -> (DispatchKey, Arc<RwLock<()>>) {
    let key = (Arc::as_ptr(orchestrator) as usize, scope, id.to_owned());
    let mut registry = project_dispatch_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let lock = registry
        .get(&key)
        .and_then(Weak::upgrade)
        .unwrap_or_else(|| {
            let created = Arc::new(RwLock::new(()));
            registry.insert(key.clone(), Arc::downgrade(&created));
            created
        });
    (key, lock)
}

pub(crate) async fn acquire_project_dispatch(
    orchestrator: &Arc<Orchestrator>,
    project_id: &str,
) -> ProjectDispatchGuard<OwnedRwLockWriteGuard<()>> {
    acquire_dispatch(orchestrator, DispatchScope::Project, project_id).await
}

pub(crate) async fn acquire_checkout_dispatch(
    orchestrator: &Arc<Orchestrator>,
    checkout: &str,
) -> ProjectDispatchGuard<OwnedRwLockWriteGuard<()>> {
    acquire_dispatch(orchestrator, DispatchScope::Checkout, checkout).await
}

async fn acquire_dispatch(
    orchestrator: &Arc<Orchestrator>,
    scope: DispatchScope,
    id: &str,
) -> ProjectDispatchGuard<OwnedRwLockWriteGuard<()>> {
    let (key, lock) = project_dispatch_lock(orchestrator, scope, id);
    let permit = Arc::clone(&lock).write_owned().await;
    ProjectDispatchGuard {
        key,
        permit: Some(permit),
        lock: Some(lock),
    }
}

pub(crate) fn try_acquire_product_edit(
    orchestrator: &Arc<Orchestrator>,
    project_id: &str,
) -> Result<ProjectDispatchGuard<OwnedRwLockWriteGuard<()>>, ()> {
    try_acquire_dispatch(orchestrator, DispatchScope::Project, project_id)
}

pub(crate) fn try_acquire_checkout_dispatch(
    orchestrator: &Arc<Orchestrator>,
    checkout: &str,
) -> Result<ProjectDispatchGuard<OwnedRwLockWriteGuard<()>>, ()> {
    try_acquire_dispatch(orchestrator, DispatchScope::Checkout, checkout)
}

pub(crate) fn try_acquire_objective_integration(
    orchestrator: &Arc<Orchestrator>,
    objective_id: &str,
) -> Result<ProjectDispatchGuard<OwnedRwLockWriteGuard<()>>, ()> {
    try_acquire_dispatch(
        orchestrator,
        DispatchScope::ObjectiveIntegration,
        objective_id,
    )
}

fn try_acquire_dispatch(
    orchestrator: &Arc<Orchestrator>,
    scope: DispatchScope,
    id: &str,
) -> Result<ProjectDispatchGuard<OwnedRwLockWriteGuard<()>>, ()> {
    let (key, lock) = project_dispatch_lock(orchestrator, scope, id);
    let permit = Arc::clone(&lock).try_write_owned().map_err(|_| ())?;
    Ok(ProjectDispatchGuard {
        key,
        permit: Some(permit),
        lock: Some(lock),
    })
}
