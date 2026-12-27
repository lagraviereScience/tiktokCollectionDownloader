export function formatBytes(bytes: number | null | undefined): string {
  if (!bytes || bytes <= 0) return '—';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let i = 0;
  while (val >= 1000 && i < units.length - 1) {
    val /= 1000;
    i += 1;
  }
  return `${val.toFixed(i === 0 ? 0 : val >= 10 ? 1 : 2)} ${units[i]}`;
}

export function formatDate(iso: string): string {
  try {
    return new Intl.DateTimeFormat(undefined, {
      dateStyle: 'medium',
      timeStyle: 'short'
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

export function statusLabel(status: string): string {
  switch (status) {
    case 'queued': return 'Queued';
    case 'discovering': return 'Discovering';
    case 'downloading': return 'Downloading';
    case 'encoding': return 'Encoding';
    case 'packaging': return 'Packaging ZIP';
    case 'validating': return 'Validating ZIP';
    case 'completed': return 'Completed';
    case 'completed_with_warnings': return 'Completed with warnings';
    case 'failed': return 'Failed';
    case 'cancelled': return 'Cancelled';
    default: return status;
  }
}

export function statusBadgeClass(status: string): string {
  switch (status) {
    case 'completed': return 'badge-ok';
    case 'completed_with_warnings': return 'badge-warn';
    case 'failed': return 'badge-danger';
    case 'queued':
    case 'discovering':
    case 'downloading':
    case 'encoding':
    case 'packaging':
    case 'validating': return 'badge-accent';
    default: return 'badge-neutral';
  }
}

export function encodingLabel(mode: string): string {
  switch (mode) {
    case 'preserve_source': return 'Original (no compression)';
    case 'as_is': return 'As is (highest quality)';
    case 'normal': return 'Normal';
    case 'aggressive': return 'Aggressive';
    default: return mode;
  }
}

export function isTerminalStatus(status: string): boolean {
  return ['completed', 'completed_with_warnings', 'failed', 'cancelled'].includes(status);
}

export function isArchiveExpired(job: {
  artifacts_deleted_at?: string | null;
  artifacts_status?: string | null;
  artifacts_expire_at?: string | null;
}): boolean {
  if (job.artifacts_deleted_at || job.artifacts_status === 'deleted') {
    return true;
  }
  if (!job.artifacts_expire_at) {
    return false;
  }
  const exp = Date.parse(job.artifacts_expire_at);
  return Number.isFinite(exp) && Date.now() >= exp;
}

export function formatTimeRemaining(expireIso: string | null | undefined): string | null {
  if (!expireIso) return null;
  const diffMs = Date.parse(expireIso) - Date.now();
  if (!Number.isFinite(diffMs)) return null;
  if (diffMs <= 0) return 'Expired';
  const totalMins = Math.floor(diffMs / 60000);
  const hours = Math.floor(totalMins / 60);
  const mins = totalMins % 60;
  if (hours > 0) {
    return `Expires in ${hours}h ${mins}m`;
  }
  return `Expires in ${Math.max(1, mins)}m`;
}
