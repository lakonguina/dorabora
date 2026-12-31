package com.dorabora

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.concurrent.atomic.AtomicBoolean

/** Internal alarm wakeup (`android:exported="false"`) coalesced to single-flight execution. */
class TickReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != PolicyAlarm.ACTION_TICK) return
        val pending = goAsync()
        enqueueTickWork(context.applicationContext) {
            pending.finish()
        }
    }

    companion object {
        private val inFlight = AtomicBoolean(false)

        fun enqueueTickWork(app: Context, onComplete: (() -> Unit)? = null) {
            if (!inFlight.compareAndSet(false, true)) {
                onComplete?.invoke()
                return
            }
            Thread {
                try {
                    runCatching { ImportedLists.seedBuiltins(app) }
                    runCatching { PolicyManager.reconcile(app) }
                        .onFailure { FirebaseCloud.recordNonFatal(app, it, "tick_reconcile") }
                    Updater.checkInBackground(app)
                    ImportedLists.refreshInBackground(app)
                    FirebaseCloud.syncOnExecutorBlocking(app)
                } finally {
                    inFlight.set(false)
                    onComplete?.invoke()
                }
            }.apply { isDaemon = true }.start()
        }
    }
}
