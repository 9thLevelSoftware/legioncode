use std::collections::{HashMap, VecDeque};

pub fn validate_task_parent_relations<'a>(
    rows: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
) -> Result<(), String> {
    let mut parents = HashMap::new();
    for (id, parent) in rows {
        if id.is_empty() || parents.insert(id, parent).is_some() {
            return Err(format!("parentId hierarchy repeats task `{id}`"));
        }
    }
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut degree: HashMap<&str, usize> = HashMap::new();
    for (&id, &parent) in &parents {
        degree.insert(id, usize::from(parent.is_some()));
        if let Some(parent) = parent {
            if parent.trim().is_empty()
                || parent.trim() != parent
                || parent == id
                || !parents.contains_key(parent)
            {
                return Err(format!("task `{id}` has invalid parentId `{parent}`"));
            }
            children.entry(parent).or_default().push(id);
        }
    }
    let mut ready: VecDeque<_> = degree
        .iter()
        .filter_map(|(&id, &count)| (count == 0).then_some(id))
        .collect();
    let mut visited = 0;
    while let Some(id) = ready.pop_front() {
        visited += 1;
        for child in children.get(id).into_iter().flatten() {
            let count = degree
                .get_mut(child)
                .ok_or("parentId hierarchy is incomplete")?;
            *count -= 1;
            if *count == 0 {
                ready.push_back(child);
            }
        }
    }
    if visited != parents.len() {
        return Err("parentId hierarchy contains a cycle".into());
    }
    Ok(())
}
