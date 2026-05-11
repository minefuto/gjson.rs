use super::path::Path;
use super::util::{pmatch, tostr, unescape};
use super::*;

struct TrieNode<'a> {
    keys: Vec<KeyChild<'a>>,
    indices: Vec<IndexChild>,
    wilds: Vec<WildChild<'a>>,
    terminals: Vec<usize>,
    count_terminals: Vec<usize>,
}

struct KeyChild<'a> {
    key: &'a [u8],
    esc: bool,
    child: usize,
}

struct IndexChild {
    index: i64,
    child: usize,
}

struct WildChild<'a> {
    pattern: &'a [u8],
    esc: bool,
    child: usize,
}

struct Trie<'a> {
    nodes: Vec<TrieNode<'a>>,
}

impl<'a> TrieNode<'a> {
    fn new() -> Self {
        TrieNode {
            keys: Vec::new(),
            indices: Vec::new(),
            wilds: Vec::new(),
            terminals: Vec::new(),
            count_terminals: Vec::new(),
        }
    }
}

impl<'a> Trie<'a> {
    fn new() -> Self {
        Trie {
            nodes: vec![TrieNode::new()],
        }
    }

    fn add_path(&mut self, path: &'a str, result_idx: usize) {
        let mut node_idx = 0;
        let mut p = Path::new(path);
        loop {
            // '#' at end of path: count terminal
            if p.comp == b"#" && !p.more() {
                self.nodes[node_idx].count_terminals.push(result_idx);
                return;
            }
            let child_idx = self.get_or_create_child(node_idx, p.comp, p.esc, p.pat);
            node_idx = child_idx;
            if !p.more() {
                self.nodes[node_idx].terminals.push(result_idx);
                return;
            }
            p = p.next();
        }
    }

    fn get_or_create_child(
        &mut self,
        node_idx: usize,
        comp: &'a [u8],
        esc: bool,
        pat: bool,
    ) -> usize {
        if pat {
            for i in 0..self.nodes[node_idx].wilds.len() {
                if self.nodes[node_idx].wilds[i].pattern == comp {
                    return self.nodes[node_idx].wilds[i].child;
                }
            }
            let child = self.nodes.len();
            self.nodes.push(TrieNode::new());
            self.nodes[node_idx]
                .wilds
                .push(WildChild { pattern: comp, esc, child });
            return child;
        }
        let maybe_idx = tostr(comp).parse::<i64>().ok();
        for i in 0..self.nodes[node_idx].keys.len() {
            if self.nodes[node_idx].keys[i].key == comp {
                return self.nodes[node_idx].keys[i].child;
            }
        }
        let child = self.nodes.len();
        self.nodes.push(TrieNode::new());
        self.nodes[node_idx]
            .keys
            .push(KeyChild { key: comp, esc, child });
        if let Some(idx) = maybe_idx {
            let pos = self.nodes[node_idx]
                .indices
                .binary_search_by_key(&idx, |ic| ic.index)
                .unwrap_or_else(|e| e);
            self.nodes[node_idx]
                .indices
                .insert(pos, IndexChild { index: idx, child });
        }
        child
    }
}

fn is_simple_path(path: &str) -> bool {
    if path.len() >= 2 && path.as_bytes()[0] == b'.' && path.as_bytes()[1] == b'.' {
        return false;
    }
    let mut p = Path::new(path);
    loop {
        if p.is_modifier() || p.is_multipath() {
            return false;
        }
        if p.comp.len() >= 2 && p.comp[0] == b'#' && p.comp[1] == b'(' {
            return false;
        }
        if p.comp == b"#" && p.sep == b'.' {
            return false;
        }
        if p.sep == b'|' {
            return false;
        }
        if !p.more() {
            break;
        }
        p = p.next();
    }
    true
}

fn match_key(key: &[u8], key_info: InfoBits, pattern: &[u8], esc: bool, pat: bool) -> bool {
    let comp = tostr(pattern);
    if key_info & INFO_ESC == INFO_ESC {
        let key_str = unescape(tostr(key));
        if pat || esc {
            pmatch(comp, &key_str[..])
        } else {
            key_str == comp
        }
    } else {
        if key.len() < 2 {
            return false;
        }
        let key_str = tostr(&key[1..key.len() - 1]);
        if pat || esc {
            pmatch(comp, key_str)
        } else {
            key_str == comp
        }
    }
}

fn skip_value(json: &[u8], i: usize) -> usize {
    if i >= json.len() {
        return i;
    }
    match json[i] {
        b'"' => scan_string(json, i).2,
        b'{' | b'[' => scan_squash(json, i).1,
        b't' => (i + 4).min(json.len()),
        b'f' => (i + 5).min(json.len()),
        b'n' => (i + 4).min(json.len()),
        b'0'..=b'9' | b'-' => scan_number(json, i).2,
        _ => i + 1,
    }
}

// Fast-forward from inside a structure (depth=1 already entered) to its matching
// close bracket. Returns the position after the closing bracket.
fn skip_to_end(json: &[u8], mut i: usize) -> usize {
    let mut depth: i32 = 1;
    while i < json.len() {
        match json[i] {
            b'"' => {
                i = scan_string(json, i).2;
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return i;
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    i
}

// Capture the raw bytes of a single JSON value starting at i.
// Returns (slice, next_i).
fn capture_value<'a>(json: &'a [u8], i: usize) -> (&'a [u8], usize) {
    if i >= json.len() {
        return (&json[0..0], i);
    }
    match json[i] {
        b'"' => {
            let (val, _, ni) = scan_string(json, i);
            (val, ni)
        }
        b'{' | b'[' => scan_squash(json, i),
        b't' => {
            let ni = (i + 4).min(json.len());
            (&json[i..ni], ni)
        }
        b'f' => {
            let ni = (i + 5).min(json.len());
            (&json[i..ni], ni)
        }
        b'n' => {
            let ni = (i + 4).min(json.len());
            (&json[i..ni], ni)
        }
        b'0'..=b'9' | b'-' => {
            let (val, _, ni) = scan_number(json, i);
            (val, ni)
        }
        _ => (&json[i..i], i + 1),
    }
}

fn fill_terminals<'json, 'p>(
    node: &TrieNode<'p>,
    slice: &'json [u8],
    index: Option<usize>,
    info: InfoBits,
    results: &mut Vec<Option<Value<'json>>>,
    remaining: &mut usize,
) {
    for &tidx in &node.terminals {
        if results[tidx].is_none() {
            results[tidx] = Some(json_from_slice(slice, index, info));
            *remaining = remaining.saturating_sub(1);
        }
    }
}

fn multi_proc_value<'json, 'p>(
    json: &'json [u8],
    i: usize,
    trie: &Trie<'p>,
    child_idx: usize,
    base_offset: usize,
    results: &mut Vec<Option<Value<'json>>>,
    remaining: &mut usize,
) -> usize {
    let s = i;
    if i >= json.len() {
        return i;
    }
    let has_terminals = !trie.nodes[child_idx].terminals.is_empty();
    let has_key_children =
        !trie.nodes[child_idx].keys.is_empty() || !trie.nodes[child_idx].wilds.is_empty();
    let has_idx_children = !trie.nodes[child_idx].indices.is_empty()
        || !trie.nodes[child_idx].count_terminals.is_empty();

    match json[i] {
        b'"' => {
            let (val, info, ni) = scan_string(json, i);
            if has_terminals {
                fill_terminals(
                    &trie.nodes[child_idx],
                    val,
                    Some(s + base_offset),
                    info | INFO_STRING,
                    results,
                    remaining,
                );
            }
            ni
        }
        b'{' => {
            if has_terminals {
                let (val, ni) = scan_squash(json, i);
                fill_terminals(
                    &trie.nodes[child_idx],
                    val,
                    Some(s + base_offset),
                    INFO_OBJECT,
                    results,
                    remaining,
                );
                if has_key_children && *remaining > 0 {
                    multi_get_obj(val, 0, trie, child_idx, base_offset + s, results, remaining);
                }
                ni
            } else if has_key_children {
                multi_get_obj(json, i, trie, child_idx, base_offset, results, remaining)
            } else {
                scan_squash(json, i).1
            }
        }
        b'[' => {
            if has_terminals {
                let (val, ni) = scan_squash(json, i);
                fill_terminals(
                    &trie.nodes[child_idx],
                    val,
                    Some(s + base_offset),
                    INFO_ARRAY,
                    results,
                    remaining,
                );
                if has_idx_children && *remaining > 0 {
                    multi_get_arr(val, 0, trie, child_idx, base_offset + s, results, remaining);
                }
                ni
            } else if has_idx_children {
                multi_get_arr(json, i, trie, child_idx, base_offset, results, remaining)
            } else {
                scan_squash(json, i).1
            }
        }
        b'-' | b'0'..=b'9' => {
            let (val, info, ni) = scan_number(json, i);
            if has_terminals {
                fill_terminals(
                    &trie.nodes[child_idx],
                    val,
                    Some(s + base_offset),
                    info | INFO_NUMBER,
                    results,
                    remaining,
                );
            }
            ni
        }
        b't' => {
            let ni = (i + 4).min(json.len());
            if has_terminals {
                fill_terminals(
                    &trie.nodes[child_idx],
                    &json[s..ni],
                    Some(s + base_offset),
                    INFO_TRUE,
                    results,
                    remaining,
                );
            }
            ni
        }
        b'f' => {
            let ni = (i + 5).min(json.len());
            if has_terminals {
                fill_terminals(
                    &trie.nodes[child_idx],
                    &json[s..ni],
                    Some(s + base_offset),
                    INFO_FALSE,
                    results,
                    remaining,
                );
            }
            ni
        }
        b'n' => {
            let ni = (i + 4).min(json.len());
            if has_terminals {
                fill_terminals(
                    &trie.nodes[child_idx],
                    &json[s..ni],
                    Some(s + base_offset),
                    INFO_NULL,
                    results,
                    remaining,
                );
            }
            ni
        }
        _ => json.len(),
    }
}

fn multi_get_obj<'json, 'p>(
    json: &'json [u8],
    mut i: usize,
    trie: &Trie<'p>,
    node_idx: usize,
    base_offset: usize,
    results: &mut Vec<Option<Value<'json>>>,
    remaining: &mut usize,
) -> usize {
    if i >= json.len() || json[i] != b'{' {
        return i;
    }
    i += 1;

    let nkeys = trie.nodes[node_idx].keys.len();
    let nwilds = trie.nodes[node_idx].wilds.len();
    let mut consumed_keys = vec![false; nkeys];
    let mut consumed_wilds = vec![false; nwilds];

    while i < json.len() {
        if *remaining == 0 {
            return json.len();
        }
        if json[i] <= b' ' || json[i] == b',' {
            i += 1;
            continue;
        }
        if json[i] == b'}' {
            i += 1;
            break;
        }
        if json[i] != b'"' {
            i += 1;
            continue;
        }

        let (key, key_info, ni) = scan_string(json, i);
        i = ni;
        while i < json.len() && (json[i] <= b' ' || json[i] == b':') {
            i += 1;
        }
        if i >= json.len() {
            break;
        }

        let mut matched: Vec<usize> = Vec::new();
        for k_idx in 0..nkeys {
            if consumed_keys[k_idx] {
                continue;
            }
            let kc_key = trie.nodes[node_idx].keys[k_idx].key;
            let kc_esc = trie.nodes[node_idx].keys[k_idx].esc;
            let kc_child = trie.nodes[node_idx].keys[k_idx].child;
            if match_key(key, key_info, kc_key, kc_esc, false) {
                matched.push(kc_child);
                consumed_keys[k_idx] = true;
            }
        }
        for w_idx in 0..nwilds {
            if consumed_wilds[w_idx] {
                continue;
            }
            let wc_pattern = trie.nodes[node_idx].wilds[w_idx].pattern;
            let wc_esc = trie.nodes[node_idx].wilds[w_idx].esc;
            let wc_child = trie.nodes[node_idx].wilds[w_idx].child;
            if match_key(key, key_info, wc_pattern, wc_esc, true) {
                matched.push(wc_child);
                consumed_wilds[w_idx] = true;
            }
        }

        if matched.is_empty() {
            i = skip_value(json, i);
        } else if matched.len() == 1 {
            i = multi_proc_value(json, i, trie, matched[0], base_offset, results, remaining);
        } else {
            let s = i;
            let (val_slice, new_i) = capture_value(json, i);
            i = new_i;
            for &child_idx in &matched {
                if *remaining > 0 {
                    let _ = multi_proc_value(
                        val_slice,
                        0,
                        trie,
                        child_idx,
                        base_offset + s,
                        results,
                        remaining,
                    );
                }
            }
        }
    }

    i
}

fn multi_get_arr<'json, 'p>(
    json: &'json [u8],
    mut i: usize,
    trie: &Trie<'p>,
    node_idx: usize,
    base_offset: usize,
    results: &mut Vec<Option<Value<'json>>>,
    remaining: &mut usize,
) -> usize {
    if i >= json.len() || json[i] != b'[' {
        return i;
    }
    i += 1;

    let has_count = !trie.nodes[node_idx].count_terminals.is_empty();
    let nindices = trie.nodes[node_idx].indices.len();
    let mut next_idx_pos = 0;
    let mut count: i64 = 0;
    let mut elem_index: i64 = 0;
    let mut found_end = false;

    'outer: while i < json.len() {
        if json[i] <= b' ' || json[i] == b',' {
            i += 1;
            continue;
        }
        if json[i] == b']' {
            i += 1;
            found_end = true;
            break;
        }

        count += 1;

        // Advance past already-satisfied indices
        while next_idx_pos < nindices
            && trie.nodes[node_idx].indices[next_idx_pos].index < elem_index
        {
            next_idx_pos += 1;
        }
        let matched_child =
            if next_idx_pos < nindices
                && trie.nodes[node_idx].indices[next_idx_pos].index == elem_index
            {
                let child = trie.nodes[node_idx].indices[next_idx_pos].child;
                next_idx_pos += 1;
                Some(child)
            } else {
                None
            };

        match matched_child {
            None => {
                if *remaining == 0 || (!has_count && next_idx_pos >= nindices) {
                    break 'outer;
                }
                i = skip_value(json, i);
            }
            Some(child_idx) => {
                i = multi_proc_value(json, i, trie, child_idx, base_offset, results, remaining);
                if *remaining == 0 || (!has_count && next_idx_pos >= nindices) {
                    break 'outer;
                }
            }
        }

        elem_index += 1;
    }

    if has_count {
        let count_str = format!("{}", count);
        let n = trie.nodes[node_idx].count_terminals.len();
        for t_i in 0..n {
            let tidx = trie.nodes[node_idx].count_terminals[t_i];
            if results[tidx].is_none() {
                results[tidx] = Some(json_from_owned(count_str.clone(), None, INFO_NUMBER));
                *remaining = remaining.saturating_sub(1);
            }
        }
    }

    if !found_end {
        if *remaining == 0 {
            return json.len();
        }
        i = skip_to_end(json, i);
    }

    i
}

fn run_trie<'json, 'p>(
    json: &'json [u8],
    trie: &Trie<'p>,
    results: &mut Vec<Option<Value<'json>>>,
    remaining: &mut usize,
) {
    let mut i = 0;
    while i < json.len() && json[i] <= b' ' {
        i += 1;
    }
    if i >= json.len() || *remaining == 0 {
        return;
    }
    match json[i] {
        b'{' => {
            multi_get_obj(json, i, trie, 0, 0, results, remaining);
        }
        b'[' => {
            multi_get_arr(json, i, trie, 0, 0, results, remaining);
        }
        _ => {}
    }
}

pub struct CompiledPaths {
    // SAFETY: trie must be dropped before _paths (Rust drops fields in declaration order).
    // Trie nodes hold &'static str pointing into the Box<str> heap data in _paths.
    // Box<str> heap data has a stable address as long as the Box is alive.
    trie: Option<Trie<'static>>,
    _paths: Vec<Box<str>>,
    simple_idxs: Vec<usize>,
    complex_idxs: Vec<usize>,
    n_paths: usize,
}

impl CompiledPaths {
    pub fn new(paths: &[&str]) -> Self {
        let owned: Vec<Box<str>> = paths.iter().map(|s| Box::from(*s)).collect();
        let mut simple_idxs = Vec::new();
        let mut complex_idxs = Vec::new();
        for (i, p) in paths.iter().enumerate() {
            if is_simple_path(p) {
                simple_idxs.push(i);
            } else {
                complex_idxs.push(i);
            }
        }
        let trie = if simple_idxs.len() >= 2 {
            let mut t = Trie::new();
            for &i in &simple_idxs {
                // SAFETY: owned[i] is a Box<str> whose heap bytes are stable until dropped.
                // The trie field is declared before _paths, so it is dropped first.
                let s: &'static str = unsafe { &*(owned[i].as_ref() as *const str) };
                t.add_path(s, i);
            }
            Some(t)
        } else {
            None
        };
        CompiledPaths { trie, _paths: owned, simple_idxs, complex_idxs, n_paths: paths.len() }
    }

    pub fn exec<'json>(&'json self, json: &'json [u8]) -> Vec<Value<'json>> {
        let mut results: Vec<Option<Value<'json>>> = (0..self.n_paths).map(|_| None).collect();
        for &i in &self.complex_idxs {
            results[i] = Some(get(tostr(json), &self._paths[i]));
        }
        match self.simple_idxs.len() {
            0 => {}
            1 => {
                let i = self.simple_idxs[0];
                results[i] = Some(get(tostr(json), &self._paths[i]));
            }
            _ => {
                if let Some(trie) = &self.trie {
                    let mut rem = self.simple_idxs.len();
                    run_trie(json, trie, &mut results, &mut rem);
                }
            }
        }
        results.into_iter().map(|o| o.unwrap_or_default()).collect()
    }
}

pub(crate) fn exec_many<'a>(json: &'a [u8], paths: &[&'a str]) -> Vec<Value<'a>> {
    if paths.is_empty() {
        return Vec::new();
    }

    let mut results: Vec<Option<Value<'a>>> = (0..paths.len()).map(|_| None).collect();
    let mut simple_idxs: Vec<usize> = Vec::new();

    for (i, &p) in paths.iter().enumerate() {
        if is_simple_path(p) {
            simple_idxs.push(i);
        } else {
            results[i] = Some(get(tostr(json), p));
        }
    }

    match simple_idxs.len() {
        0 => {}
        1 => {
            let i = simple_idxs[0];
            results[i] = Some(get(tostr(json), paths[i]));
        }
        _ => {
            let mut trie = Trie::new();
            for &i in &simple_idxs {
                trie.add_path(paths[i], i);
            }
            let mut remaining = simple_idxs.len();
            run_trie(json, &trie, &mut results, &mut remaining);
        }
    }

    results.into_iter().map(|o| o.unwrap_or_default()).collect()
}
