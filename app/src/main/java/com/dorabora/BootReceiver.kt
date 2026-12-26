package com.dorabora

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** System-only boot receiver (`Intent.ACTION_BOOT_COMPLETED` is a protected system broadcast). */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        TickReceiver.enqueueTickWork(context.applicationContext)
    }
}
