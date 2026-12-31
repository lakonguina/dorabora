package com.dorabora

import android.net.Uri
import com.dorabora.core.matchesDomain as coreMatchesDomain
import com.dorabora.core.matchesUrl as coreMatchesUrl
import com.dorabora.core.urlHost as coreUrlHost
import com.dorabora.core.urlPath as coreUrlPath

/**
 * Web blocking rules, shared by the DNS firewall and the in-house browser.
 *
 * Delegates directly to the shared Rust `dorabora_core` crate via UniFFI so Android and desktop
 * match URLs and domains identically.
 */
object UrlRules {

    const val SAFESEARCH_ELEMENT_ID = "google.com|Strict SafeSearch (all search engines)"

    private val GOOGLE_SEARCH_HOST_RE =
        Regex("^(www\\.|images\\.|video\\.)?google\\.([a-z]{2,3}|co\\.[a-z]{2}|com\\.[a-z]{2})$")

    /** Host of a pattern or URL: without scheme, path, query or port. */
    fun host(s: String): String = coreUrlHost(s)

    /** Path of a pattern or URL: starts with '/', or "" if none. */
    fun path(s: String): String = coreUrlPath(s)

    /** DNS: the queried domain is the pattern's host or one of its sub-domains. */
    fun matchesDomain(domain: String, pattern: String): Boolean = coreMatchesDomain(domain, pattern)

    /** Browser: same host (or sub-domain) AND path = the pattern's or a sub-page. */
    fun matchesUrl(url: String, pattern: String): Boolean = coreMatchesUrl(url, pattern)

    /**
     * Rewrites search-engine navigation URLs to enforce Strict SafeSearch query parameters
     * before the HTTP request leaves GeckoView (parity with Desktop MV3 DNR `queryTransform`).
     * Returns `null` when [rawUrl] already satisfies Strict SafeSearch or is not a search query.
     */
    fun rewriteSafeSearchUrl(rawUrl: String): String? {
        if (!rawUrl.startsWith("http://", ignoreCase = true) &&
            !rawUrl.startsWith("https://", ignoreCase = true)
        ) {
            return null
        }
        val uri = runCatching { Uri.parse(rawUrl) }.getOrNull() ?: return null
        val host = uri.host?.lowercase()?.trimEnd('.') ?: return null
        val path = uri.path.orEmpty().ifEmpty { "/" }

        if (GOOGLE_SEARCH_HOST_RE.matches(host)) {
            if (path == "/safesearch" || path.startsWith("/safesearch/")) {
                return uri.buildUpon().path("/").clearQuery().build().toString()
            }
            if (path == "/search" || path == "/images" || path == "/videosearch") {
                return replaceQueryParams(
                    uri,
                    mapOf("safe" to "active", "ssui" to "on"),
                )
            }
            return null
        }

        if (host == "bing.com" || host == "www.bing.com" || host == "cn.bing.com") {
            if (path == "/search" ||
                path.startsWith("/images/search") ||
                path.startsWith("/videos/search") ||
                path.startsWith("/news/search")
            ) {
                return replaceQueryParams(uri, mapOf("adlt" to "strict"))
            }
            return null
        }

        if (host == "duckduckgo.com" || host.endsWith(".duckduckgo.com")) {
            if (path == "/settings" || path.startsWith("/settings/")) {
                return "https://safe.duckduckgo.com/"
            }
            if (uri.getQueryParameter("q") != null) {
                return replaceQueryParams(uri, mapOf("kp" to "1"))
            }
            return null
        }

        if (host == "search.brave.com") {
            if (path == "/goggles" || path.startsWith("/goggles/")) {
                return "https://search.brave.com/"
            }
            if (path == "/search" || path == "/images" || path == "/videos" || path == "/news") {
                return replaceQueryParams(uri, mapOf("safesearch" to "strict"))
            }
            return null
        }

        if (host == "ecosia.org" || host == "www.ecosia.org") {
            if (path == "/search" || path == "/images" || path == "/videos") {
                return replaceQueryParams(uri, mapOf("safe" to "active"))
            }
            return null
        }

        if (host == "qwant.com" || host == "www.qwant.com") {
            if (uri.getQueryParameter("q") != null) {
                return replaceQueryParams(uri, mapOf("s" to "2", "safe" to "1"))
            }
            return null
        }

        if (host == "search.yahoo.com" || host.endsWith(".search.yahoo.com")) {
            if (path.startsWith("/search")) {
                return replaceQueryParams(uri, mapOf("vm" to "r"))
            }
            return null
        }

        return null
    }

    private fun replaceQueryParams(uri: Uri, enforced: Map<String, String>): String? {
        val allMatch = enforced.all { (k, v) ->
            uri.getQueryParameter(k)?.equals(v, ignoreCase = false) == true
        }
        if (allMatch) return null

        val builder = uri.buildUpon().clearQuery()
        for (name in uri.queryParameterNames) {
            if (name in enforced) continue
            for (value in uri.getQueryParameters(name)) {
                builder.appendQueryParameter(name, value)
            }
        }
        for ((k, v) in enforced) {
            builder.appendQueryParameter(k, v)
        }
        return builder.build().toString()
    }
}
