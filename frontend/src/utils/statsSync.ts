export const ARCHIVE_STATS_UPDATED_EVENT = 'cbit-archive:stats-updated';

let broadcastChannel: BroadcastChannel | null = null;
try {
  if (typeof window !== 'undefined' && 'BroadcastChannel' in window) {
    broadcastChannel = new BroadcastChannel('cbit-archive-sync');
  }
} catch {
  broadcastChannel = null;
}

const subscribers = new Set<() => void>();

/**
 * Notifies all active components and tabs that the archive question paper
 * or course count has been mutated (e.g., paper deleted, restored, or approved).
 */
export function notifyArchiveStatsUpdated() {
  // 1. Notify local in-memory subscribers
  subscribers.forEach((cb) => {
    try {
      cb();
    } catch (e) {
      console.error('Error invoking archive stats subscriber:', e);
    }
  });

  // 2. Dispatch window DOM event if in browser
  if (typeof window !== 'undefined') {
    try {
      window.dispatchEvent(new CustomEvent(ARCHIVE_STATS_UPDATED_EVENT));
    } catch {
      // Ignore
    }
  }

  // 3. Broadcast across tabs via BroadcastChannel
  try {
    broadcastChannel?.postMessage({ type: 'STATS_UPDATED', timestamp: Date.now() });
  } catch {
    // Ignore broadcast errors
  }
}

/**
 * Subscribes to archive mutation events (cross-component, cross-tab, window focus, visibility).
 * Automatically executes onUpdate callback so that statistics remain synchronized.
 */
export function subscribeArchiveStats(onUpdate: () => void): () => void {
  subscribers.add(onUpdate);

  const handleUpdate = () => onUpdate();

  if (typeof window !== 'undefined') {
    window.addEventListener(ARCHIVE_STATS_UPDATED_EVENT, handleUpdate);
    window.addEventListener('focus', handleUpdate);
  }

  const handleVisibility = () => {
    if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
      onUpdate();
    }
  };
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', handleVisibility);
  }

  const handleBroadcast = (event: MessageEvent) => {
    if (event.data?.type === 'STATS_UPDATED') {
      onUpdate();
    }
  };
  broadcastChannel?.addEventListener('message', handleBroadcast);

  return () => {
    subscribers.delete(onUpdate);
    if (typeof window !== 'undefined') {
      window.removeEventListener(ARCHIVE_STATS_UPDATED_EVENT, handleUpdate);
      window.removeEventListener('focus', handleUpdate);
    }
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', handleVisibility);
    }
    broadcastChannel?.removeEventListener('message', handleBroadcast);
  };
}
