//! Imported domain blocklist parser, multi-source deduplicator, and O(labels) suffix matcher.

use std::collections::{BTreeSet, HashSet};

const SINK_IPS: &[&str] = &["0.0.0.0", "127.0.0.1", "::1", "::"];

/// Walks a host up its labels (`a.b.c` -> `a.b.c`, `b.c`, `c`) testing each against `set`.
pub fn suffix_match(host: &str, set: &HashSet<String>) -> bool {
    let clean = host.trim().trim_end_matches('.');
    if set.is_empty() || clean.is_empty() {
        return false;
    }
    let mut h = clean;
    loop {
        if set.contains(h) {
            return true;
        }
        match h.find('.') {
            Some(dot) => h = &h[dot + 1..],
            None => return false,
        }
    }
}

/// Zero-allocation suffix lookup directly over a `BTreeSet<String>`.
pub fn suffix_match_btree(host: &str, set: &BTreeSet<String>) -> bool {
    let clean = host.trim().trim_end_matches('.');
    if set.is_empty() || clean.is_empty() {
        return false;
    }
    let mut h = clean;
    loop {
        if set.contains(h) {
            return true;
        }
        match h.find('.') {
            Some(dot) => h = &h[dot + 1..],
            None => return false,
        }
    }
}

fn is_valid_blocklist_domain(domain: &str) -> bool {
    domain.len() >= 3
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
        && domain != "localhost"
        && domain != "localhost.localdomain"
        && !domain.starts_with("0.0.0.0")
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

fn parse_blocklist_into(text: &str, out: &mut HashSet<String>) {
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty()
            || line.starts_with('!')
            || line.starts_with('[')
            || line.starts_with("@@")
        {
            continue;
        }
        // Support AdGuard / uBlock DNS domain syntax: `||example.com^` or `||example.com^$important`
        if let Some(adblock_rest) = line.strip_prefix("||") {
            let before_opts = adblock_rest.split('$').next().unwrap_or("");
            let cleaned = before_opts.trim_end_matches('^').trim_end_matches('.');
            if !cleaned.contains('/') && !cleaned.contains('*') {
                let lower = cleaned.to_ascii_lowercase();
                let domain = lower.strip_prefix("www.").unwrap_or(&lower);
                if is_valid_blocklist_domain(domain) {
                    out.insert(domain.to_string());
                }
            }
            continue;
        }

        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        let candidates: Vec<&str> = if !rest.is_empty() {
            if SINK_IPS.contains(&first) {
                rest
            } else {
                continue;
            }
        } else {
            vec![first]
        };
        for domain_raw in candidates {
            let lower = domain_raw.trim_end_matches('.').to_ascii_lowercase();
            let unstarred = lower.strip_prefix("*.").unwrap_or(&lower);
            let domain = unstarred.strip_prefix("www.").unwrap_or(unstarred);
            if is_valid_blocklist_domain(domain) {
                out.insert(domain.to_string());
            }
        }
    }
}

/// Drops redundant child subdomains (`sub.example.com`) when a parent domain (`example.com`)
/// is already present in `set`, preserving identical `suffix_match` behavior with less memory.
pub fn prune_redundant_subdomains(set: &mut HashSet<String>) {
    if set.len() < 2 {
        return;
    }
    let redundant: Vec<String> = set
        .iter()
        .filter(|domain| {
            let mut rest = domain.as_str();
            while let Some(dot) = rest.find('.') {
                rest = &rest[dot + 1..];
                if set.contains(rest) {
                    return true;
                }
            }
            false
        })
        .cloned()
        .collect();
    for d in redundant {
        set.remove(&d);
    }
}

/// Parses a hosts-file / wildcard / AdGuard domain blocklist into bare lowercase root domains.
pub fn parse_blocklist(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    parse_blocklist_into(text, &mut out);
    prune_redundant_subdomains(&mut out);
    out
}

/// Parses and merges multiple upstream blocklist documents into a single suffix-pruned domain set.
pub fn parse_and_merge_blocklists<'a>(
    chunks: impl IntoIterator<Item = &'a str>,
) -> HashSet<String> {
    let mut out = HashSet::new();
    for chunk in chunks {
        parse_blocklist_into(chunk, &mut out);
    }
    prune_redundant_subdomains(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hosts_wildcards_adguard_and_prunes_child_subdomains() {
        let doc_a = "\
            # comment\n\
            ! adblock comment\n\
            [Adblock Plus 2.0]\n\
            @@||allowed.com^\n\
            ||adult-local.fr^\n\
            ||mirror.adult-local.fr^$important\n\
            *.cams-example.de\n\
            0.0.0.0 tube-example.es www.tube-example.es\n\
            fr.tube-example.es\n";
        let doc_b = "extra-nsfw.jp\nm.extra-nsfw.jp\n";
        let merged = parse_and_merge_blocklists([doc_a, doc_b]);
        assert!(merged.contains("adult-local.fr"));
        assert!(!merged.contains("mirror.adult-local.fr"));
        assert!(merged.contains("cams-example.de"));
        assert!(merged.contains("tube-example.es"));
        assert!(!merged.contains("fr.tube-example.es"));
        assert!(merged.contains("extra-nsfw.jp"));
        assert!(!merged.contains("m.extra-nsfw.jp"));
        assert!(!merged.contains("allowed.com"));
        assert!(suffix_match("fr.tube-example.es", &merged));
        assert!(suffix_match("mirror.adult-local.fr", &merged));
    }
}
