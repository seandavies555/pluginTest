use std::collections::HashSet;

use uuid::Uuid;

#[derive(Debug, Default, Clone)]
pub struct FilterChain {
    pub id: Uuid,
    pub filter_ids: HashSet<Uuid>,
}
