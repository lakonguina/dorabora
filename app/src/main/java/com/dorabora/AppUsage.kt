package com.dorabora

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.os.Build
import android.os.PowerManager
import android.os.Process
import java.util.Calendar

/**
 * System-measured foreground time per app, for the `app:` minutes quota. Reads
 * [UsageStatsManager], which needs the one-time "Usage access" grant (see [hasPermission]);
 * without it this reports 0, so an app quota simply does not enforce until granted.
 */
object AppUsage {

    fun hasPermission(context: Context): Boolean {
        val aom = context.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
        val op = AppOpsManager.OPSTR_GET_USAGE_STATS
        val mode = if (Build.VERSION.SDK_INT >= 29) {
            aom.unsafeCheckOpNoThrow(op, Process.myUid(), context.packageName)
        } else {
            @Suppress("DEPRECATION")
            aom.checkOpNoThrow(op, Process.myUid(), context.packageName)
        }
        return mode == AppOpsManager.MODE_ALLOWED
    }

    /**
     * Single-pass foreground seconds today for all [targetPkgs] clipped to `[00:00, now]`.
     * Scans `UsageStatsManager.queryEvents` once instead of `O(K)` Binder dumps.
     */
    fun foregroundSecondsTodayMap(context: Context, targetPkgs: Set<String>): Map<String, Long> {
        if (targetPkgs.isEmpty() || !hasPermission(context)) return emptyMap()
        val usm = context.getSystemService(Context.USAGE_STATS_SERVICE) as? UsageStatsManager
            ?: return emptyMap()
        val dayStart = startOfDayMillis()
        val now = System.currentTimeMillis()
        if (now <= dayStart) return emptyMap()

        val events = runCatching { usm.queryEvents(dayStart, now) }.getOrNull() ?: return emptyMap()
        val ev = UsageEvents.Event()
        val totalsMs = HashMap<String, Long>(targetPkgs.size)
        var activePkg: String? = null
        var activeSinceMs = 0L
        var activeClassName: String? = null

        while (events.hasNextEvent()) {
            events.getNextEvent(ev)
            val eventPkg = ev.packageName.orEmpty()
            val ts = ev.timeStamp.coerceIn(dayStart, now)
            when (ev.eventType) {
                UsageEvents.Event.ACTIVITY_RESUMED -> {
                    val curPkg = activePkg
                    if (curPkg != null && curPkg != eventPkg) {
                        totalsMs[curPkg] = (totalsMs[curPkg] ?: 0L) + (ts - activeSinceMs).coerceAtLeast(0L)
                        activePkg = null
                        activeClassName = null
                    }
                    if (eventPkg in targetPkgs) {
                        if (activePkg == null) activeSinceMs = ts
                        activePkg = eventPkg
                        activeClassName = ev.className
                    }
                }
                UsageEvents.Event.ACTIVITY_PAUSED,
                UsageEvents.Event.ACTIVITY_STOPPED -> {
                    if (activePkg != null && eventPkg == activePkg) {
                        val cls = ev.className
                        if (cls.isNullOrEmpty() || activeClassName.isNullOrEmpty() || cls == activeClassName) {
                            totalsMs[eventPkg] = (totalsMs[eventPkg] ?: 0L) + (ts - activeSinceMs).coerceAtLeast(0L)
                            activePkg = null
                            activeClassName = null
                        }
                    }
                }
                UsageEvents.Event.SCREEN_NON_INTERACTIVE,
                UsageEvents.Event.KEYGUARD_SHOWN -> {
                    val curPkg = activePkg
                    if (curPkg != null) {
                        totalsMs[curPkg] = (totalsMs[curPkg] ?: 0L) + (ts - activeSinceMs).coerceAtLeast(0L)
                        activePkg = null
                        activeClassName = null
                    }
                }
            }
        }
        val power = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
        val curPkg = activePkg
        if (curPkg != null && (power == null || power.isInteractive)) {
            totalsMs[curPkg] = (totalsMs[curPkg] ?: 0L) + (now - activeSinceMs).coerceAtLeast(0L)
        }
        return totalsMs.mapValues { (_, ms) -> (ms / 1000L).coerceAtLeast(0L) }
    }

    /** Exact foreground seconds today for [pkg] clipped to `[00:00, now]`. */
    fun foregroundSecondsToday(context: Context, pkg: String): Long =
        foregroundSecondsTodayMap(context, setOf(pkg))[pkg] ?: 0L

    private fun startOfDayMillis(): Long {
        val c = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0)
            set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
        }
        return c.timeInMillis
    }
}
