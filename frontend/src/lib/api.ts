import type {
  DiscoveredCollection,
  EncodingMode,
  JobDetail,
  JobSummary,
  ProfileDiscoveryResult,
  RecentProfile,
  User
} from './types';

class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const res = await fetch(path, {
    credentials: 'same-origin',
    headers: {
      'Content-Type': 'application/json',
      ...(init.headers || {})
    },
    ...init
  });

  if (res.status === 204) {
    return undefined as T;
  }

  let data: unknown = null;
  try {
    data = await res.json();
  } catch {
    // ignore empty body
  }

  if (!res.ok) {
    const msg =
      (data as { error?: { message?: string } })?.error?.message ||
      `Request failed (${res.status})`;
    throw new ApiError(res.status, msg);
  }
  return data as T;
}

export const api = {
  me: () => request<User>('/api/auth/me'),
  register: (login: string, password: string) =>
    request<User>('/api/auth/register', {
      method: 'POST',
      body: JSON.stringify({ login, password })
    }),
  login: (login: string, password: string) =>
    request<User>('/api/auth/login', {
      method: 'POST',
      body: JSON.stringify({ login, password })
    }),
  logout: () => request<void>('/api/auth/logout', { method: 'POST' }),
  deleteAccount: () => request<void>('/api/auth/account', { method: 'DELETE' }),
  discover: (profile_url: string) =>
    request<ProfileDiscoveryResult>('/api/discover', {
      method: 'POST',
      body: JSON.stringify({ profile_url })
    }),
  listRecentProfiles: () =>
    request<{ profiles: RecentProfile[] }>('/api/profiles/recent'),
  saveRecentProfile: (profile_url: string, display_name?: string | null) =>
    request<RecentProfile>('/api/profiles/recent', {
      method: 'POST',
      body: JSON.stringify({ profile_url, display_name: display_name ?? null })
    }),
  deleteRecentProfile: (id: string) =>
    request<void>(`/api/profiles/recent/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),
  clearRecentProfiles: () =>
    request<void>('/api/profiles/recent', {
      method: 'DELETE'
    }),
  createJob: (payload: {
    profile_url: string;
    collections: Pick<
      DiscoveredCollection,
      'collection_id' | 'name' | 'collection_url' | 'is_favorites' | 'video_count'
    >[];
    encoding_mode: EncodingMode;
    max_video_size_mb: number | null;
    include_comments: boolean;
    avoid_h265: boolean;
  }) =>
    request<JobSummary>('/api/jobs', {
      method: 'POST',
      body: JSON.stringify(payload)
    }),
  listJobs: () => request<JobSummary[]>('/api/jobs'),
  getJob: (id: string) => request<JobDetail>(`/api/jobs/${encodeURIComponent(id)}`),
  cancelJob: (id: string) =>
    request<JobSummary>(`/api/jobs/${encodeURIComponent(id)}/cancel`, { method: 'POST' }),
  deleteJob: (id: string) =>
    request<void>(`/api/jobs/${encodeURIComponent(id)}`, { method: 'DELETE' })
};

export { ApiError };
