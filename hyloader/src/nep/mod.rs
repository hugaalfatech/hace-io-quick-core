use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::RwLock;

use crate::core::{ArtifactLocator, EntryHandler, LinkWelder, RuntimeAdapter, TopologyResolver};
use crate::error::{HyloaderError, Result};
use crate::types::{
    ArtifactRef, DependencyGraph, LinkedGraph, LoadRequest, LoadedArtifactMap, LoadedInstance,
    ResolvedArtifact,
};

#[derive(Debug, Clone)]
pub struct OpaqueInstance {
    artifact_id: String,
}

impl OpaqueInstance {
    pub fn new(artifact_id: impl Into<String>) -> Self {
        Self {
            artifact_id: artifact_id.into(),
        }
    }
}

impl LoadedInstance for OpaqueInstance {
    fn artifact_id(&self) -> &str {
        &self.artifact_id
    }
}

#[derive(Debug, Default)]
pub struct InMemoryRuntimeAdapter {
    load_ops: AtomicUsize,
    unload_ops: AtomicUsize,
}

impl InMemoryRuntimeAdapter {
    pub fn load_count(&self) -> usize {
        self.load_ops.load(Ordering::Relaxed)
    }

    pub fn unload_count(&self) -> usize {
        self.unload_ops.load(Ordering::Relaxed)
    }
}

impl RuntimeAdapter for InMemoryRuntimeAdapter {
    fn load(&self, resolved: &ResolvedArtifact) -> Result<Arc<dyn LoadedInstance>> {
        self.load_ops.fetch_add(1, Ordering::Relaxed);
        Ok(Arc::new(OpaqueInstance::new(resolved.artifact.id.clone())))
    }

    fn unload(&self, _instance: Arc<dyn LoadedInstance>) -> Result<()> {
        self.unload_ops.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct PassthroughArtifactLocator;

impl ArtifactLocator for PassthroughArtifactLocator {
    fn locate(&self, artifact: &ArtifactRef) -> Result<ResolvedArtifact> {
        Ok(ResolvedArtifact {
            artifact: artifact.clone(),
            fetch_uri: artifact.path.clone(),
            bytes: None,
        })
    }
}

#[derive(Debug, Default)]
pub struct NoopLinkWelder;

impl LinkWelder for NoopLinkWelder {
    fn link(&self, graph: &DependencyGraph, _loaded: &LoadedArtifactMap) -> Result<LinkedGraph> {
        Ok(LinkedGraph {
            order: graph.load_order()?,
        })
    }
}

#[derive(Default)]
pub struct StaticTopologyResolver {
    graphs: RwLock<BTreeMap<String, DependencyGraph>>,
    context_roots: RwLock<BTreeMap<String, String>>,
}

impl StaticTopologyResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_graph_for_context(
        &self,
        context: impl Into<String>,
        graph: DependencyGraph,
    ) -> Result<()> {
        let root = graph.root.clone();

        self.graphs
            .write()
            .map_err(|_| HyloaderError::LockPoisoned("resolver.graphs"))?
            .insert(root.clone(), graph);

        self.context_roots
            .write()
            .map_err(|_| HyloaderError::LockPoisoned("resolver.context_roots"))?
            .insert(context.into(), root);

        Ok(())
    }

    pub fn register_graph(&self, graph: DependencyGraph) -> Result<()> {
        let root = graph.root.clone();
        self.graphs
            .write()
            .map_err(|_| HyloaderError::LockPoisoned("resolver.graphs"))?
            .insert(root, graph);
        Ok(())
    }
}

impl TopologyResolver for StaticTopologyResolver {
    fn resolve(&self, request: &LoadRequest) -> Result<DependencyGraph> {
        let root = match &request.root_artifact {
            Some(root) => root.clone(),
            None => self
                .context_roots
                .read()
                .map_err(|_| HyloaderError::LockPoisoned("resolver.context_roots"))?
                .get(&request.context)
                .cloned()
                .ok_or_else(|| {
                    HyloaderError::Resolution(format!(
                        "no root mapping for context '{}'",
                        request.context
                    ))
                })?,
        };

        self.graphs
            .read()
            .map_err(|_| HyloaderError::LockPoisoned("resolver.graphs"))?
            .get(&root)
            .cloned()
            .ok_or_else(|| HyloaderError::Resolution(format!("unknown root '{}'", root)))
    }
}

#[derive(Debug, Default, Clone)]
pub struct MapEntryHandler {
    roots: BTreeMap<String, String>,
}

impl MapEntryHandler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_mapping(mut self, context: impl Into<String>, root: impl Into<String>) -> Self {
        self.roots.insert(context.into(), root.into());
        self
    }
}

impl EntryHandler for MapEntryHandler {
    fn resolve_root(&self, context: &str) -> Option<String> {
        self.roots.get(context).cloned()
    }
}
