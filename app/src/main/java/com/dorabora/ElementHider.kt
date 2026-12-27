package com.dorabora

import java.util.concurrent.CopyOnWriteArrayList

/**
 * Coordinates reactive propagation of active `dorabora_core` cosmetic feed-hiding rules
 * (`effectiveEnabledElements`) from [Store], [PolicyManager],
 * and [AndroidUiBridge] to the active [com.dorabora.engine.BrowserEngine].
 */
object ElementHider {
    private val listeners = CopyOnWriteArrayList<(List<String>) -> Unit>()

    fun addListener(listener: (List<String>) -> Unit) {
        listeners.add(listener)
    }

    fun removeListener(listener: (List<String>) -> Unit) {
        listeners.remove(listener)
    }

    fun currentState(store: Store): List<String> = runCatching {
        store.core.snapshot().effectiveEnabledElements
    }.getOrElse { emptyList() }

    fun sync(store: Store, onComplete: (() -> Unit)? = null) {
        val enabled = currentState(store)
        for (listener in listeners) {
            runCatching { listener(enabled) }
        }
        onComplete?.invoke()
    }
}
