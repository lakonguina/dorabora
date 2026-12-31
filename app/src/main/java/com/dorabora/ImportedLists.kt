package com.dorabora

import android.content.Context
import com.dorabora.core.expandBlocklistSources
import com.dorabora.core.parseBlocklist as coreParseBlocklist
import com.dorabora.core.suffixMatch as coreSuffixMatch

/**
 * Imported domain blocklists (including multi-source global NSFW & gambling mega-lists).
 * Storage, multi-source deduplication, sidecar persistence, and O(labels) matching all run in Rust.
 */
object ImportCache {
    /** No-op retained for callers/tests; the Rust core invalidates its own cache on write. */
    fun invalidate() {}
}

fun Store.importDomains(listId: String): Set<String> = core.importDomains(listId).toSet()

fun Store.importCount(listId: String): Int =
    core.snapshot().listImportCounts[listId]?.toInt() ?: 0

fun Store.setImportDomains(listId: String, domains: Set<String>) =
    core.setImportDomains(listId, domains.toList())

fun Store.clearImportDomains(listId: String) = core.setImportDomains(listId, emptyList())

private const val REFRESH_INTERVAL_MS = 24 * 3_600_000L

private fun Store.lastRefresh(listId: String): Long = core.lastImportRefresh(listId)

/**
 * Re-fetches every imported blocklist whose source hasn't been pulled in [REFRESH_INTERVAL_MS],
 * off the main thread, merging all expanded upstream sources inside Rust.
 */
object ImportedLists {
    /** Expands [sourceUrl] into its upstream HTTPS source URLs and downloads every reachable chunk. */
    fun downloadChunks(sourceUrl: String): List<String> {
        val sources = expandBlocklistSources(sourceUrl)
        if (sources.isEmpty()) return emptyList()
        val chunks = ArrayList<String>(sources.size)
        for (u in sources) {
            Downloads.getText(u)?.let { chunks.add(it) }
        }
        return chunks
    }

    fun refreshInBackground(context: Context) {
        val app = context.applicationContext
        Thread { runCatching { refresh(app) } }.apply { isDaemon = true }.start()
    }

    /** Seeds the bundled Nitter & Redlib instance blocklists once via the shared Rust core. */
    fun seedBuiltins(context: Context) {
        val store = Store.get(context)
        if (runCatching { store.core.seedBuiltinBlocklists() }.getOrDefault(false)) {
            PolicyManager.reconcileAsync(context)
        }
    }

    private fun refresh(context: Context) {
        val store = Store.get(context)
        val now = System.currentTimeMillis()
        var changed = false
        for (list in store.ruleLists().filter { it.imported }) {
            val url = list.sourceUrl ?: continue
            if (now - store.lastRefresh(list.id) < REFRESH_INTERVAL_MS) continue
            val chunks = downloadChunks(url)
            if (chunks.isEmpty()) continue
            val listChanged = runCatching {
                store.core.refreshImportedListTexts(list.id, chunks)
            }.getOrDefault(false)
            if (listChanged) {
                changed = true
            }
        }
        if (changed) PolicyManager.reconcile(context)
    }
}

/** Every blocked domain across all imported lists, as one set. */
fun Store.allImportedDomains(): Set<String> = core.allImportedDomains().toSet()

/** True when [host] (or any parent domain) is in the imported blocklists. O(labels). */
fun Store.isDomainImportBlocked(host: String): Boolean = core.isDomainImportBlocked(host)

/** True when the imported blocklists cover [url]'s host. */
fun Store.isUrlImportBlocked(url: String): Boolean = core.isUrlImportBlocked(url)

/** Walks a host up its labels (a.b.c -> a.b.c, b.c, c) testing each against [set]. */
fun suffixMatch(host: String, set: Set<String>): Boolean = coreSuffixMatch(host, set.toList())

/** Parses a hosts-file / domain-list blocklist into bare domains via the Rust core. */
fun parseBlocklist(text: String): Set<String> = coreParseBlocklist(text).toSet()
