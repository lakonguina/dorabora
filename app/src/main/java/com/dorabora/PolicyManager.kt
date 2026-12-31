package com.dorabora

import android.app.admin.DevicePolicyManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.UserManager
import androidx.webkit.WebViewCompat
import java.util.TimeZone
import java.util.concurrent.atomic.AtomicBoolean

data class PolicyReport(val isDeviceOwner: Boolean, val text: String)

/**
 * Matures due pending actions, then pushes the desired [Store] state to the device.
 * Idempotent and self-healing: callable at will (app open, alarm, boot).
 */
object PolicyManager {

    private val reconcileRunning = AtomicBoolean(false)
    private val reconcileQueued = AtomicBoolean(false)
    @Volatile private var lastAppliedBlockedApps: Set<String>? = null
    @Volatile private var lastAppliedManagedApps: Set<String>? = null

    /** Forces the next [reconcile] to re-push app suspension/hiding (e.g. after a pre-blocked package is installed). */
    fun invalidateAppCache() {
        lastAppliedBlockedApps = null
        lastAppliedManagedApps = null
    }

    /**
     * Coalesced background reconcile: guarantees at most ONE background thread ever hammers
     * Android's `DevicePolicyManager` / `PackageManager` Binder IPC at a time, eliminating
     * thread storms and UI mutex contention on wakeup.
     */
    fun reconcileAsync(context: Context) {
        val app = context.applicationContext
        reconcileQueued.set(true)
        if (!reconcileRunning.compareAndSet(false, true)) {
            return
        }
        Thread {
            try {
                while (reconcileQueued.getAndSet(false)) {
                    runCatching { reconcile(app) }
                }
            } finally {
                reconcileRunning.set(false)
                if (reconcileQueued.get()) {
                    reconcileAsync(app)
                }
            }
        }.apply { isDaemon = true }.start()
    }

    fun isDeviceOwnerFast(context: Context): Boolean = runCatching {
        val dpm = context.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
        dpm.isDeviceOwnerApp(context.packageName)
    }.getOrDefault(false)

    fun reconcile(context: Context): PolicyReport {
        val store = Store.get(context)
        val nextWake = store.mature()
        ElementHider.sync(store) // matured hide-rule disables take effect even without Device Owner
        val dpm = context.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
        val admin = AdminReceiver.componentName(context)
        val pkg = context.packageName
        if (!dpm.isDeviceOwnerApp(pkg)) {
            val wake = listOfNotNull(nextWake, store.nextWindowBoundaryMillis()).minOrNull()
            PolicyAlarm.schedule(context, wake)
            return notOwnerReport(pkg)
        }

        val lines = mutableListOf<String>()
        if (!store.repaired) { // one-time orphan thaw after a reinstall
            OrphanRepair.run(dpm, admin, context.packageManager, store.blocked, pkg)
            store.markRepaired()
        }
        val quotas = store.quotas()
        val hasUsagePerm = AppUsage.hasPermission(context)
        val trackedApps = (
            store.quotaListAppPackages() +
                quotas.keys.filter { it.startsWith("app:") }.map { it.removePrefix("app:") }
            ).toSet()
        val usageMap = AppUsage.foregroundSecondsTodayMap(context, trackedApps)
        foldAppUsage(store, trackedApps, usageMap)
        applyAppBlocks(dpm, admin, store, context, quotas, hasUsagePerm, usageMap, lines)
        FirewallPolicy.apply(context, true, lockdown = store.firewallLockdown) // filter always on
        hardenAndDefaultBrowser(dpm, admin, pkg, lines)
        val wake = listOfNotNull(nextWake, store.nextWindowBoundaryMillis(), appQuotaWake(store, quotas, usageMap)).minOrNull()
        PolicyAlarm.schedule(context, wake)
        if (wake != null) {
            val mins = ((wake - System.currentTimeMillis()) / 60_000L).coerceAtLeast(0)
            lines += "Next check in ~$mins min"
        }
        return PolicyReport(true, "✅ Device Owner active.\n\n" + lines.joinToString("\n"))
    }

    private fun notOwnerReport(pkg: String) = PolicyReport(false, buildString {
        appendLine("⛔ Not Device Owner.")
        appendLine()
        appendLine("On a reset phone, with no Google account:")
        appendLine("adb shell dpm set-device-owner $pkg/.AdminReceiver")
    })

    // Each managed app: hidden (invisible) AND suspended (frozen), so a blocked app
    // can't be reopened. On unblock: the reverse.
    /**
     * App packages whose daily minutes quota is set and already spent today (system-measured).
     * Fails closed if Usage Access permission is revoked while app/list quotas exist, preventing
     * quota bypass via Android Settings -> Special app access -> Usage access.
     */
    private fun quotaExhaustedApps(
        store: Store,
        quotas: Map<String, Int>,
        hasUsagePerm: Boolean,
        usageMap: Map<String, Long>,
    ): Set<String> {
        if (!hasUsagePerm) {
            val direct = quotas.entries
                .filter { it.key.startsWith("app:") && it.value > 0 }
                .map { it.key.removePrefix("app:") }
            return (direct + store.quotaListAppPackages()).toSet()
        }
        return quotas.entries.asSequence()
            .filter { it.key.startsWith("app:") }
            .map { it.key.removePrefix("app:") to it.value }
            .filter { (pkg, limitMin) -> (usageMap[pkg] ?: 0L) >= limitMin * 60L }
            .map { it.first }
            .toSet()
    }

    /** Soonest instant an app or shared list-app quota runs out (to wake and freeze it), or null. */
    private fun appQuotaWake(
        store: Store,
        quotas: Map<String, Int>,
        usageMap: Map<String, Long>,
    ): Long? =
        quotas.entries.mapNotNull { (key, limitMin) ->
            val limit = limitMin * 60L
            when {
                key.startsWith("app:") -> {
                    val pkg = key.removePrefix("app:")
                    val used = usageMap[pkg] ?: 0L
                    if (used >= limit) nextMidnightMillis() else System.currentTimeMillis() + (limit - used) * 1000L
                }
                key.startsWith("list:") -> {
                    val lid = key.removePrefix("list:")
                    val hasApp = store.membersOf(lid).any { it.startsWith("app:") }
                    if (!hasApp) return@mapNotNull null
                    val used = store.listUsedSeconds(lid).toLong()
                    if (used >= limit) nextMidnightMillis() else System.currentTimeMillis() + (limit - used) * 1000L
                }
                else -> null
            }
        }.minOrNull()

    /**
     * Writes each quota-tracked app's system-measured foreground seconds today into the shared
     * usage counters (keyed `app:<pkg>`), covering both shared list quotas and standalone app quotas.
     */
    private fun foldAppUsage(
        store: Store,
        trackedApps: Set<String>,
        usageMap: Map<String, Long>,
    ) {
        for (pkg in trackedApps) {
            store.setUsageSeconds(ScheduleKeys.app(pkg), (usageMap[pkg] ?: 0L).toInt())
        }
    }

    private fun applyAppBlocks(
        dpm: DevicePolicyManager,
        admin: ComponentName,
        store: Store,
        context: Context,
        quotas: Map<String, Int>,
        hasUsagePerm: Boolean,
        usageMap: Map<String, Long>,
        lines: MutableList<String>,
    ) {
        val protectedPkgs = setOfNotNull(
            context.packageName,
            runCatching { WebViewCompat.getCurrentWebViewPackage(context)?.packageName }.getOrNull(),
            "com.google.android.webview",
            "com.android.webview",
        )
        val quotaApps = quotas.keys.filter { it.startsWith("app:") }.map { it.removePrefix("app:") }.toSet()
        val blocked = (store.effectiveBlockedApps() + quotaExhaustedApps(store, quotas, hasUsagePerm, usageMap)) - protectedPkgs
        val managed = (store.known + store.windowedAppPackages() + quotaApps + store.allAppFacets()) - protectedPkgs

        if (blocked != lastAppliedBlockedApps || managed != lastAppliedManagedApps) {
            val toBlock = managed.intersect(blocked)
            val toUnblock = managed - blocked
            if (toBlock.isNotEmpty()) {
                runCatching { dpm.setPackagesSuspended(admin, toBlock.toTypedArray(), true) }
                for (p in toBlock) {
                    runCatching { dpm.setApplicationHidden(admin, p, true) }
                }
            }
            if (toUnblock.isNotEmpty()) {
                for (p in toUnblock) {
                    runCatching { dpm.setApplicationHidden(admin, p, false) }
                }
                runCatching { dpm.setPackagesSuspended(admin, toUnblock.toTypedArray(), false) }
            }
            lastAppliedBlockedApps = blocked
            lastAppliedManagedApps = managed
        }
        lines += "Blocked apps: ${blocked.size}"
    }

    private fun hardenAndDefaultBrowser(
        dpm: DevicePolicyManager, admin: ComponentName, pkg: String, lines: MutableList<String>,
    ) {
        runCatching { dpm.setUninstallBlocked(admin, pkg, true) }
        // Prevent "Force stop" and "Clear storage" on Dorabora in Android Settings (API 30+).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            runCatching { dpm.setUserControlDisabledPackages(admin, listOf(pkg)) }
        } else {
            runCatching { dpm.addUserRestriction(admin, UserManager.DISALLOW_APPS_CONTROL) }
        }
        if (!BuildConfig.DEBUG) {
            runCatching { dpm.addUserRestriction(admin, UserManager.DISALLOW_DEBUGGING_FEATURES) }
        }
        for (restriction in HARDENING_RESTRICTIONS) {
            runCatching { dpm.addUserRestriction(admin, restriction) }
        }
        // Prevent Private DNS (DNS-over-TLS) from bypassing Dorabora's VPN DNS filter (API 29+).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            runCatching { dpm.addUserRestriction(admin, UserManager.DISALLOW_CONFIG_PRIVATE_DNS) }
        }
        runCatching {
            dpm.clearPackagePersistentPreferredActivities(admin, pkg)
            val web = IntentFilter(Intent.ACTION_VIEW).apply {
                addCategory(Intent.CATEGORY_DEFAULT)
                addCategory(Intent.CATEGORY_BROWSABLE)
                addDataScheme("http")
                addDataScheme("https")
            }
            dpm.addPersistentPreferredActivity(admin, web, ComponentName(pkg, "$pkg.BrowserActivity"))
        }
        lines += "Default browser & anti-tamper: enforced"
    }

    private val HARDENING_RESTRICTIONS = listOf(
        UserManager.DISALLOW_SAFE_BOOT,
        UserManager.DISALLOW_ADD_USER,
        UserManager.DISALLOW_CONFIG_VPN,
        UserManager.DISALLOW_CONFIG_DATE_TIME,
        UserManager.DISALLOW_FACTORY_RESET,
    )

    /**
     * Pluckeye-style delay-gated uninstall: ONLY releases Device Owner and launches the system
     * uninstall dialog when `dorabora_core` confirms `uninstall_authorized == true` (after the
     * full configured reflection delay has matured).
     */
    fun releaseDeviceOwnerForUninstall(context: Context): Boolean {
        val store = Store.get(context)
        val snapJson = runCatching {
            org.json.JSONObject(store.core.dispatchRpc("""{"op":"get_snapshot"}""").responseJson)
                .optJSONObject("snapshot")
        }.getOrNull()
        if (snapJson?.optBoolean("uninstall_authorized", false) != true) {
            return false
        }
        val dpm = context.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
        val admin = AdminReceiver.componentName(context)
        val pkg = context.packageName
        if (dpm.isDeviceOwnerApp(pkg)) {
            OrphanRepair.run(dpm, admin, context.packageManager, emptySet(), pkg)
            runCatching { dpm.setAlwaysOnVpnPackage(admin, null, false) }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                runCatching { dpm.setUserControlDisabledPackages(admin, emptyList()) }
            }
            runCatching { dpm.clearUserRestriction(admin, UserManager.DISALLOW_APPS_CONTROL) }
            runCatching { dpm.clearUserRestriction(admin, UserManager.DISALLOW_DEBUGGING_FEATURES) }
            for (restriction in HARDENING_RESTRICTIONS) {
                runCatching { dpm.clearUserRestriction(admin, restriction) }
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                runCatching { dpm.clearUserRestriction(admin, UserManager.DISALLOW_CONFIG_PRIVATE_DNS) }
            }
            runCatching { dpm.clearPackagePersistentPreferredActivities(admin, pkg) }
            runCatching { dpm.setUninstallBlocked(admin, pkg, false) }
            @Suppress("DEPRECATION")
            runCatching { dpm.clearDeviceOwnerApp(pkg) }
        }
        runCatching {
            if (dpm.isAdminActive(admin)) {
                dpm.removeActiveAdmin(admin)
            }
        }
        runCatching {
            val uninstallIntent = Intent(Intent.ACTION_DELETE, android.net.Uri.parse("package:$pkg")).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(uninstallIntent)
        }
        return true
    }
}
