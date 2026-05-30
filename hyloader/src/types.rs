use core::fmt;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::error::{HyloaderError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArtifactKind {
    Nep,
    Cap,
    Cep,
    Fem,
    Ape,
    Me,
}

impl ArtifactKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ArtifactKind::Nep => "nep",
            ArtifactKind::Cap => "cap",
            ArtifactKind::Cep => "cep",
            ArtifactKind::Fem => "fem",
            ArtifactKind::Ape => "ape",
            ArtifactKind::Me => "me",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuntimeClass {
    Wasm,
    So,
    Dll,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactRef {
    pub id: String,
    pub kind: ArtifactKind,
    pub runtime: RuntimeClass,
    pub path: String,
    pub expected_fah: Option<String>,
    pub version: Option<String>,
}

impl ArtifactRef {
    pub fn new(
        id: impl Into<String>,
        kind: ArtifactKind,
        runtime: RuntimeClass,
        path: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            runtime,
            path: path.into(),
            expected_fah: None,
            version: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyEdge {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default)]
pub struct DependencyGraph {
    pub root: String,
    pub artifacts: BTreeMap<String, ArtifactRef>,
    pub edges: Vec<DependencyEdge>,
}

impl DependencyGraph {
    pub fn new(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            artifacts: BTreeMap::new(),
            edges: Vec::new(),
        }
    }

    pub fn add_artifact(&mut self, artifact: ArtifactRef) {
        self.artifacts.insert(artifact.id.clone(), artifact);
    }

    pub fn add_edge(&mut self, from: impl Into<String>, to: impl Into<String>) {
        self.edges.push(DependencyEdge {
            from: from.into(),
            to: to.into(),
        });
    }

    pub fn load_order(&self) -> Result<Vec<String>> {
        if self.root.is_empty() {
            return Err(HyloaderError::InvalidGraph(
                "root artifact cannot be empty".to_owned(),
            ));
        }
        if !self.artifacts.contains_key(&self.root) {
            return Err(HyloaderError::InvalidGraph(format!(
                "root artifact '{}' is missing",
                self.root
            )));
        }

        let mut indegree: BTreeMap<String, usize> = self
            .artifacts
            .keys()
            .cloned()
            .map(|id| (id, 0usize))
            .collect();
        let mut adjacency: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for edge in &self.edges {
            if !self.artifacts.contains_key(&edge.from) {
                return Err(HyloaderError::InvalidGraph(format!(
                    "edge source '{}' does not exist",
                    edge.from
                )));
            }
            if !self.artifacts.contains_key(&edge.to) {
                return Err(HyloaderError::InvalidGraph(format!(
                    "edge target '{}' does not exist",
                    edge.to
                )));
            }

            *indegree.entry(edge.to.clone()).or_default() += 1;
            adjacency
                .entry(edge.from.clone())
                .or_default()
                .push(edge.to.clone());
        }

        let mut queue: VecDeque<String> = indegree
            .iter()
            .filter_map(|(id, deg)| if *deg == 0 { Some(id.clone()) } else { None })
            .collect();

        let mut order = Vec::with_capacity(self.artifacts.len());

        while let Some(node) = queue.pop_front() {
            order.push(node.clone());

            if let Some(next_nodes) = adjacency.get(&node) {
                let mut sorted = next_nodes.clone();
                sorted.sort();

                for next in sorted {
                    if let Some(deg) = indegree.get_mut(&next) {
                        *deg -= 1;
                        if *deg == 0 {
                            queue.push_back(next);
                        }
                    }
                }
            }
        }

        if order.len() != self.artifacts.len() {
            return Err(HyloaderError::InvalidGraph(
                "circular dependency detected".to_owned(),
            ));
        }

        Ok(order)
    }
}

#[derive(Debug, Clone)]
pub struct LoadRequest {
    pub entry_kind: ArtifactKind,
    pub context: String,
    pub root_artifact: Option<String>,
    pub idle_ttl: Option<Duration>,
}

impl LoadRequest {
    pub fn with_root(
        entry_kind: ArtifactKind,
        context: impl Into<String>,
        root: impl Into<String>,
    ) -> Self {
        Self {
            entry_kind,
            context: context.into(),
            root_artifact: Some(root.into()),
            idle_ttl: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedArtifact {
    pub artifact: ArtifactRef,
    pub fetch_uri: String,
    pub bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default)]
pub struct LinkedGraph {
    pub order: Vec<String>,
}

pub trait LoadedInstance: Send + Sync {
    fn artifact_id(&self) -> &str;
}

#[derive(Clone)]
pub struct LoadedArtifactHandle {
    pub artifact: ArtifactRef,
    pub instance: Arc<dyn LoadedInstance>,
}

impl fmt::Debug for LoadedArtifactHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadedArtifactHandle")
            .field("artifact", &self.artifact)
            .field("instance_artifact_id", &self.instance.artifact_id())
            .finish()
    }
}

pub type LoadedArtifactMap = BTreeMap<String, LoadedArtifactHandle>;
pub type ResolvedArtifactMap = BTreeMap<String, ResolvedArtifact>;

#[derive(Debug, Clone)]
pub struct ExecutionCapsule {
    pub graph: Arc<DependencyGraph>,
    pub linked: LinkedGraph,
    pub resolved: ResolvedArtifactMap,
    pub loaded: LoadedArtifactMap,
    pub prepared_at: Instant,
    pub idle_ttl: Duration,
}
