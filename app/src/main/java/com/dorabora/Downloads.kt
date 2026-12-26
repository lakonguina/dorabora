package com.dorabora

import android.content.Context
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.URL
import java.util.zip.GZIPInputStream

/** Raw network access for the [Updater] and blocklist imports: HTTPS-only, size-capped. */
object Downloads {

    private const val CONNECT_TIMEOUT_MS = 10_000
    private const val READ_TIMEOUT_MS = 25_000
    private const val APK_READ_TIMEOUT_MS = 60_000
    private const val MAX_REDIRECTS = 5
    private const val MAX_TEXT_BYTES = 32 * 1024 * 1024 // 32 MiB uncompressed
    private const val MAX_APK_BYTES = 256L * 1024 * 1024 // 256 MiB
    private const val USER_AGENT = "Dorabora-Updater"

    /** Body of a GET request as text (with transparent gzip decompression and retries). */
    fun getText(url: String): String? {
        repeat(3) { attempt ->
            if (attempt > 0) runCatching { Thread.sleep(600L * attempt) }
            val result = runCatching {
                val conn = openFollowingRedirects(url, READ_TIMEOUT_MS, acceptGzip = true)
                try {
                    if (conn.responseCode !in 200..299) return@runCatching null
                    val rawStream = conn.inputStream
                    val decodedStream = if (conn.contentEncoding?.contains("gzip", ignoreCase = true) == true) {
                        GZIPInputStream(rawStream)
                    } else {
                        rawStream
                    }
                    readBoundedBytes(decodedStream, MAX_TEXT_BYTES).toString(Charsets.UTF_8)
                } finally {
                    conn.disconnect()
                }
            }.getOrNull()
            if (result != null) return result
        }
        return null
    }

    /** Body of a GET request as raw bytes, or null on failure / non-2xx HTTP. */
    fun getBytes(url: String): ByteArray? = runCatching {
        val conn = openFollowingRedirects(url, READ_TIMEOUT_MS)
        try {
            if (conn.responseCode !in 200..299) return null
            readBoundedBytes(conn.inputStream, MAX_TEXT_BYTES)
        } finally {
            conn.disconnect()
        }
    }.getOrNull()

    /** Downloads [url] to an internal file with retries, returning the file or null. */
    fun toApk(context: Context, url: String): File? {
        val out = File(context.filesDir, "update.apk")
        repeat(2) { attempt ->
            if (attempt > 0) runCatching { Thread.sleep(1000L) }
            val ok = runCatching {
                val conn = openFollowingRedirects(url, APK_READ_TIMEOUT_MS)
                try {
                    if (conn.responseCode !in 200..299) return@runCatching false
                    val expectedLen = conn.contentLengthLong
                    if (expectedLen > MAX_APK_BYTES) return@runCatching false
                    var written = 0L
                    val buf = ByteArray(16 * 1024)
                    conn.inputStream.use { input ->
                        out.outputStream().use { fos ->
                            while (true) {
                                val n = input.read(buf)
                                if (n < 0) break
                                written += n
                                if (written > MAX_APK_BYTES) {
                                    throw IllegalStateException("APK exceeds size limit")
                                }
                                fos.write(buf, 0, n)
                            }
                        }
                    }
                    written > 0L && (expectedLen <= 0L || written == expectedLen)
                } finally {
                    conn.disconnect()
                }
            }.getOrDefault(false)
            if (ok) return out
            runCatching { out.delete() }
        }
        return null
    }

    private fun isPrivateOrBlockedAddr(addr: InetAddress): Boolean {
        if (
            addr.isLoopbackAddress ||
            addr.isAnyLocalAddress ||
            addr.isLinkLocalAddress ||
            addr.isSiteLocalAddress ||
            addr.isMulticastAddress
        ) {
            return true
        }
        val bytes = addr.address ?: return true
        if (bytes.size == 4) {
            val b0 = bytes[0].toInt() and 0xff
            val b1 = bytes[1].toInt() and 0xff
            // Block 0.0.0.0/8 and RFC 6598 CGNAT 100.64.0.0/10
            if (b0 == 0 || (b0 == 100 && b1 in 64..127)) return true
        } else if (bytes.size == 16) {
            val b0 = bytes[0].toInt() and 0xff
            // Block RFC 4193 IPv6 Unique Local Addresses fc00::/7 (fc00..fdff)
            if ((b0 and 0xfe) == 0xfc) return true
        }
        return false
    }

    private fun validateHttpsUrl(raw: String): URL {
        val parsed = URL(raw)
        require(parsed.protocol.equals("https", ignoreCase = true)) {
            "Only HTTPS URLs are allowed"
        }
        require(parsed.userInfo.isNullOrEmpty()) {
            "Credentials in URL are forbidden"
        }
        val host = parsed.host.lowercase().removeSurrounding("[", "]")
        require(
            host.isNotBlank() &&
                host != "localhost" &&
                !host.endsWith(".localhost") &&
                !host.endsWith(".local") &&
                !host.endsWith(".internal"),
        ) {
            "Blocked target host"
        }
        val addrs = runCatching { InetAddress.getAllByName(host) }.getOrNull()
        require(!addrs.isNullOrEmpty()) { "Unable to resolve target host" }
        for (addr in addrs) {
            require(!isPrivateOrBlockedAddr(addr)) { "Blocked private/loopback address" }
        }
        return parsed
    }

    private fun openFollowingRedirects(
        initialUrl: String,
        readTimeoutMs: Int,
        acceptGzip: Boolean = false,
    ): HttpURLConnection {
        var current = validateHttpsUrl(initialUrl)
        repeat(MAX_REDIRECTS + 1) { hop ->
            val conn = (current.openConnection() as HttpURLConnection).apply {
                connectTimeout = CONNECT_TIMEOUT_MS
                readTimeout = readTimeoutMs
                setRequestProperty("User-Agent", USER_AGENT)
                if (acceptGzip) {
                    setRequestProperty("Accept-Encoding", "gzip")
                }
                if (current.host.equals("api.github.com", ignoreCase = true)) {
                    setRequestProperty("Accept", "application/vnd.github+json")
                }
                instanceFollowRedirects = false
            }
            val code = conn.responseCode
            if (code in 300..399) {
                val loc = conn.getHeaderField("Location")
                conn.disconnect()
                require(!loc.isNullOrBlank() && hop < MAX_REDIRECTS) { "Invalid or excessive redirect" }
                current = validateHttpsUrl(URL(current, loc).toString())
            } else {
                return conn
            }
        }
        throw IllegalStateException("Too many redirects")
    }

    private fun readBoundedBytes(stream: InputStream, maxBytes: Int): ByteArray {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(8 * 1024)
        var total = 0
        stream.use { input ->
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > maxBytes) {
                    throw IllegalStateException("Response exceeds $maxBytes bytes")
                }
                out.write(buf, 0, n)
            }
        }
        return out.toByteArray()
    }
}
