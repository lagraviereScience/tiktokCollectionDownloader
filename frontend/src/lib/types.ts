export type EncodingMode = 'preserve_source' | 'as_is' | 'normal' | 'aggressive';

export interface User {
  id: string;
  login: string;
}

export interface RecentProfile {
  id: string;
  profile_url: string;
  username: string;
  display_name: string | null;
  created_at: string;
  last_used_at: string;
}

export interface DiscoveredCollection {
  collection_id: string;
  name: string;
  video_count: number;
  is_favorites: boolean;
  collection_url: string;
  cover_url: string | null;
}

export interface ProfileDiscoveryResult {
  profile_url: string;
  username: string;
  nickname: string | null;
  avatar_url: string | null;
  private_account: boolean;
  open_favorite: boolean;
  favorites_available: boolean;
  favorites_note: string | null;
  collections: DiscoveredCollection[];
  warnings: string[];
}

export interface JobSummary {
  id: string;
  profile_url: string;
  profile_username: string;
  encoding_mode: EncodingMode;
  max_video_size_bytes: number | null;
  include_comments: boolean;
  avoid_h265: boolean;
  status: string;
  stage_message: string;
  current_collection: string | null;
  current_video: string | null;
  total_collections: number;
  total_videos: number;
  completed_videos: number;
  failed_videos: number;
  comments_complete_videos: number;
  comments_partial_videos: number;
  comments_unavailable_videos: number;
  comments_failed_videos: number;
  total_text_comments: number;
  total_replies_retrieved: number;
  archive_size_bytes: number | null;
  archive_ready: boolean;
  archive_validated: boolean;
  overall_progress: number;
  video_progress: number;
  comment_progress: number;
  packaging_progress: number;
  error_summary: string | null;
  created_at: string;
  updated_at: string;
  started_at: string | null;
  finished_at: string | null;
  artifacts_expire_at: string | null;
  artifacts_deleted_at: string | null;
  artifacts_status: string;
}

export interface JobCollectionDto {
  id: string;
  collection_id: string;
  name: string;
  folder_name: string;
  is_favorites: boolean;
  position: number;
  reported_video_count: number;
  discovered_video_count: number;
  status: string;
}

export interface JobVideoFailureDto {
  video_id: string;
  collection_name: string;
  title: string;
  error_message: string;
}

export interface JobPipelineCounts {
  queued_download: number;
  downloading: number;
  queued_compression: number;
  encoding: number;
  completed: number;
  failed: number;
  comments_pending: number;
  comments_fetching: number;
  comments_complete: number;
  comments_partial: number;
  comments_unavailable: number;
  comments_failed: number;
  comments_skipped: number;
}

export interface JobDetail extends JobSummary {
  collections: JobCollectionDto[];
  failures: JobVideoFailureDto[];
  pipeline?: JobPipelineCounts;
}
