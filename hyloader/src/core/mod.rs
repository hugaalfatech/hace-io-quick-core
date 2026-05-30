use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::bridge::{ExecutionBridge, HandoffReceipt};
use crate::cache::InstanceCache;
use crate::error::{HyloaderError, Result};
use crate::types::{
    ArtifactKind, ArtifactRef, DependencyGraph, ExecutionCapsule, LinkedGraph, LoadRequest,
    LoadedArtifactHandle, LoadedArtifactMap, LoadedInstance, ResolvedArtifact, ResolvedArtifactMap,
};

pub trait TopologyResolver: Send + Sync {
    fn resolve(&self, request: &LoadRequest) -> Result<DependencyGraph>;
}

pub trait ArtifactLocator: Send + Sync {
    fn locate(&self, artifact: &ArtifactRef) -> Result<ResolvedArtifact>;
}

pub trait DependencyValidator: Send + Sync {
    fn validate(&self, graph: &DependencyGraph) -> Result<()>;
}

pub trait RuntimeAdapter: Send + Sync {
    fn load(&self, resolved: &ResolvedArtifact) -> Result<Arc<dyn LoadedInstance>>;

    fn unload(&self, _instance: Arc<dyn LoadedInstance>) -> Result<()> {
        Ok(())
    }
}

pub trait LinkWelder: Send + Sync {
    fn link(&self, graph: &DependencyGraph, loaded: &LoadedArtifactMap) -> Result<LinkedGraph>;
}

pub trait EntryHandler: Send + Sync {
    fn resolve_root(&self, context: &str) -> Option<String>;
}

#[derive(Debug, Clone)]
pub struct HyloaderConfig {
    pub max_cached_instances: usize,
    pub default_idle_ttl: Duration,
}

impl Default for HyloaderConfig {
    fn default() -> Self {
        Self {
            max_cached_instances: 64,
            default_idle_ttl: Duration::from_secs(30),
        }
    }
}

pub struct Hyloader {
    config: HyloaderConfig,
    resolver: Arc<dyn TopologyResolver>,
    locator: Arc<dyn ArtifactLocator>,
    validator: Arc<dyn DependencyValidator>,
    runtime: Arc<dyn RuntimeAdapter>,
    welder: Arc<dyn LinkWelder>,
    cache: Mutex<InstanceCache>,
    entries: Mutex<BTreeMap<ArtifactKind, Arc<dyn EntryHandler>>>,
}

impl Hyloader {
    pub fn new(
        config: HyloaderConfig,
        resolver: Arc<dyn TopologyResolver>,
        locator: Arc<dyn ArtifactLocator>,
        validator: Arc<dyn DependencyValidator>,
        runtime: Arc<dyn RuntimeAdapter>,
        welder: Arc<dyn LinkWelder>,
    ) -> Self {
        let cache = InstanceCache::new(config.max_cached_instances, config.default_idle_ttl);

        Self {
            config,
            resolver,
            locator,
            validator,
            runtime,
            welder,
            cache: Mutex::new(cache),
            entries: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn register_entry(&self, kind: ArtifactKind, handler: Arc<dyn EntryHandler>) -> Result<()> {
        let mut entries = self.lock_entries()?;
        entries.insert(kind, handler);
        Ok(())
    }

    pub fn bootstrap(&self) -> Result<()> {
        self.flush_expired()
    }

    pub fn prepare_capsule(&self, request: &LoadRequest) -> Result<ExecutionCapsule> {
        self.flush_expired()?;

        let root = self.resolve_root(request)?;
        let mut effective = request.clone();
        effective.root_artifact = Some(root);

        let graph = self.resolver.resolve(&effective)?;
        self.validator.validate(&graph)?;

        let load_order = graph.load_order()?;
        let mut loaded = LoadedArtifactMap::new();
        let mut resolved_artifacts = ResolvedArtifactMap::new();

        for artifact_id in load_order {
            let artifact = graph
                .artifacts
                .get(&artifact_id)
                .cloned()
                .ok_or_else(|| HyloaderError::ArtifactMissing(artifact_id.clone()))?;
            let resolved = self.locator.locate(&artifact)?;
            resolved_artifacts.insert(artifact_id.clone(), resolved.clone());

            if let Some(cached) = self.lock_cache()?.get(&artifact_id) {
                loaded.insert(
                    artifact_id,
                    LoadedArtifactHandle {
                        artifact: cached.artifact,
                        instance: cached.instance,
                    },
                );
                continue;
            }

            let instance = self.runtime.load(&resolved)?;

            let evicted = self
                .lock_cache()?
                .insert(artifact.clone(), Arc::clone(&instance));

            self.unload_instances(evicted)?;

            loaded.insert(artifact_id, LoadedArtifactHandle { artifact, instance });
        }

        let linked = self.welder.link(&graph, &loaded)?;

        Ok(ExecutionCapsule {
            graph: Arc::new(graph),
            linked,
            resolved: resolved_artifacts,
            loaded,
            prepared_at: Instant::now(),
            idle_ttl: request.idle_ttl.unwrap_or(self.config.default_idle_ttl),
        })
    }

    pub fn handoff(
        &self,
        capsule: ExecutionCapsule,
        bridge: &dyn ExecutionBridge,
    ) -> Result<HandoffReceipt> {
        bridge.handoff(capsule)
    }

    pub fn cache_size(&self) -> Result<usize> {
        Ok(self.lock_cache()?.len())
    }

    fn resolve_root(&self, request: &LoadRequest) -> Result<String> {
        if let Some(root) = &request.root_artifact {
            return Ok(root.clone());
        }

        let handler = self.lock_entries()?.get(&request.entry_kind).cloned();

        match handler {
            Some(handler) => {
                handler
                    .resolve_root(&request.context)
                    .ok_or_else(|| HyloaderError::MissingRoot {
                        entry_kind: request.entry_kind,
                        context: request.context.clone(),
                    })
            }
            None => Err(HyloaderError::MissingEntryHandler {
                entry_kind: request.entry_kind,
            }),
        }
    }

    fn flush_expired(&self) -> Result<()> {
        let evicted = self.lock_cache()?.evict_expired();
        self.unload_instances(evicted)
    }

    fn unload_instances(&self, instances: Vec<Arc<dyn LoadedInstance>>) -> Result<()> {
        for instance in instances {
            self.runtime.unload(instance)?;
        }
        Ok(())
    }

    fn lock_cache(&self) -> Result<MutexGuard<'_, InstanceCache>> {
        self.cache
            .lock()
            .map_err(|_| HyloaderError::LockPoisoned("cache"))
    }

    fn lock_entries(
        &self,
    ) -> Result<MutexGuard<'_, BTreeMap<ArtifactKind, Arc<dyn EntryHandler>>>> {
        self.entries
            .lock()
            .map_err(|_| HyloaderError::LockPoisoned("entries"))
    }
}

#[derive(Debug, Default)]
pub struct BasicDependencyValidator;

impl DependencyValidator for BasicDependencyValidator {
    fn validate(&self, graph: &DependencyGraph) -> Result<()> {
        if graph.root.is_empty() {
            return Err(HyloaderError::Validation(
                "dependency graph root cannot be empty".to_owned(),
            ));
        }
        if !graph.artifacts.contains_key(&graph.root) {
            return Err(HyloaderError::Validation(format!(
                "dependency graph is missing root '{}'",
                graph.root
            )));
        }

        graph
            .load_order()
            .map(|_| ())
            .map_err(|err| HyloaderError::Validation(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::nep::{
        InMemoryRuntimeAdapter, MapEntryHandler, NoopLinkWelder, PassthroughArtifactLocator,
        StaticTopologyResolver,
    };
    use crate::types::{ArtifactRef, RuntimeClass};

    #[test]
    fn cache_hit_avoids_duplicate_load() {
        let resolver = Arc::new(StaticTopologyResolver::new());

        let mut graph = DependencyGraph::new("fem.alpha");
        graph.add_artifact(ArtifactRef::new(
            "fem.alpha",
            ArtifactKind::Fem,
            RuntimeClass::Native,
            "ho:/partners/hacex/engine/fem/alpha/main.so",
        ));
        graph.add_artifact(ArtifactRef::new(
            "nep.manifest",
            ArtifactKind::Nep,
            RuntimeClass::Wasm,
            "ho:/partners/hacex/engine/nep/manifest-parser.wasm",
        ));
        graph.add_edge("fem.alpha", "nep.manifest");

        resolver
            .register_graph_for_context("ctx.alpha", graph)
            .expect("register graph");

        let runtime = Arc::new(InMemoryRuntimeAdapter::default());
        let runtime_adapter: Arc<dyn RuntimeAdapter> = runtime.clone();

        let hyloader = Hyloader::new(
            HyloaderConfig {
                max_cached_instances: 8,
                default_idle_ttl: Duration::from_secs(120),
            },
            resolver,
            Arc::new(PassthroughArtifactLocator),
            Arc::new(BasicDependencyValidator),
            runtime_adapter,
            Arc::new(NoopLinkWelder),
        );

        let request = LoadRequest {
            entry_kind: ArtifactKind::Fem,
            context: "ctx.alpha".to_owned(),
            root_artifact: Some("fem.alpha".to_owned()),
            idle_ttl: None,
        };

        let first = hyloader.prepare_capsule(&request).expect("first prepare");
        let second = hyloader.prepare_capsule(&request).expect("second prepare");

        assert_eq!(first.loaded.len(), 2);
        assert_eq!(second.loaded.len(), 2);
        assert_eq!(runtime.load_count(), 2);
    }

    #[test]
    fn resolves_root_via_registered_entry_handler() {
        let resolver = Arc::new(StaticTopologyResolver::new());

        let mut graph = DependencyGraph::new("me.gamma");
        graph.add_artifact(ArtifactRef::new(
            "me.gamma",
            ArtifactKind::Me,
            RuntimeClass::Native,
            "ho:/partners/hacex/engine/me/gamma/main.so",
        ));

        resolver
            .register_graph_for_context("ctx.gamma", graph)
            .expect("register graph");

        let runtime: Arc<dyn RuntimeAdapter> = Arc::new(InMemoryRuntimeAdapter::default());

        let hyloader = Hyloader::new(
            HyloaderConfig::default(),
            resolver,
            Arc::new(PassthroughArtifactLocator),
            Arc::new(BasicDependencyValidator),
            runtime,
            Arc::new(NoopLinkWelder),
        );

        let entry = MapEntryHandler::new().with_mapping("ctx.gamma", "me.gamma");
        hyloader
            .register_entry(ArtifactKind::Me, Arc::new(entry))
            .expect("register entry");

        let request = LoadRequest {
            entry_kind: ArtifactKind::Me,
            context: "ctx.gamma".to_owned(),
            root_artifact: None,
            idle_ttl: None,
        };

        let capsule = hyloader.prepare_capsule(&request).expect("prepare capsule");
        assert_eq!(capsule.graph.root, "me.gamma");
        assert_eq!(capsule.loaded.len(), 1);
    }
}
