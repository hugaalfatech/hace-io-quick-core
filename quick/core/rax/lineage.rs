use std::collections::HashMap;

pub struct Lineage {
    pub root: u64,
    pub parent: HashMap<u64, u64>,
    pub children: HashMap<u64, Vec<u64>>,
}

impl Lineage {
    pub fn new(root: u64) -> Self {
        Self {
            root,
            parent: HashMap::new(),
            children: HashMap::new(),
        }
    }

    pub fn link(&mut self, parent: u64, child: u64) {
        self.parent.insert(child, parent);
        self.children.entry(parent).or_default().push(child);
    }

    pub fn subtree(&self, root: u64) -> Vec<u64> {
        let mut result = vec![root];
        if let Some(children) = self.children.get(&root) {
            for &c in children {
                result.extend(self.subtree(c));
            }
        }
        result
    }
}