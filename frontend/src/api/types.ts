export interface UserMe {
  user_id: number;
  email: string;
  display_name: string;
}

export interface TeamListItem {
  team_id: number;
  name: string;
  course_code: string | null;
  role: "LEADER" | "MEMBER";
  member_count: number;
}

export interface TeamMemberInfo {
  member_id: number;
  user_id: number;
  display_name: string;
  role: "LEADER" | "MEMBER";
  consented: boolean;
}

export interface TeamSettings {
  w_chat: number;
  w_git: number;
  w_drive: number;
  w_consistency: number;
  w_peer: number;
  project_start: string;
  project_end: string;
  invite_code: string | null;
  discord_guild_id: string | null;
}

export interface TeamDetail {
  team_id: number;
  name: string;
  course_code: string | null;
  my_member_id: number;
  my_role: "LEADER" | "MEMBER";
  members: TeamMemberInfo[];
  settings: TeamSettings;
}

export interface MappedAccount {
  account_id: number;
  member_id: number;
  provider: string;
  external_key: string;
  external_name: string | null;
}

export interface CandidateAccount {
  provider: string;
  external_key: string;
  external_name: string | null;
  hint: string | null;
}

export interface AccountsResponse {
  mapped: MappedAccount[];
  candidates: CandidateAccount[];
}

export interface SourceItem {
  source_id: number;
  provider: string;
  external_ref: string;
  display_name: string | null;
  last_cursor: string | null;
  last_job: {
    job_id: number;
    status: string;
    fetched_count: number;
  } | null;
}

export interface DiscordChannel {
  channel_id: string;
  name: string;
  selected: boolean;
}

export interface JobInfo {
  job_id: number;
  source_id: number;
  provider: string;
  mode: string;
  status: "QUEUED" | "RUNNING" | "DONE" | "FAILED";
  fetched_count: number;
  failed_lines: number;
  message: string | null;
  started_at: string | null;
  finished_at: string | null;
  result: Record<string, unknown> | null;
}

export interface AreaScores {
  chat: number;
  deliverable: number;
}

export interface DashboardMember {
  member_id: number;
  display_name: string;
  total: number;
  ratio_to_avg: number;
  rank: number;
  label: "LEADER" | "CONTRIBUTOR" | "PASSIVE" | "FREE_RIDER";
  areas: AreaScores;
}

export interface DashboardResponse {
  calc_date: string;
  team_avg: number;
  weights: AreaScores;
  members: DashboardMember[];
  weekly: { week_start: string; member_id: number; activity: number }[];
  disclaimer: string;
}

export interface EvidenceResponse {
  member_id: number;
  display_name: string;
  areas: AreaScores;
  git: {
    commits: {
      sha: string;
      at: string;
      message: string;
      added: number;
      deleted: number;
      excluded: boolean;
      exclude_reason: string | null;
    }[];
  };
  chat: {
    by_category: Record<string, number>;
    avg_reply_min: number | null;
    unanswered: number;
    summaries: { week_start: string; text: string }[];
  };
  drive: {
    activities: { at: string; action: string; title: string }[];
  };
  peer: {
    received: number;
    avg: number | null;
    comments: string[];
  };
}

export interface PeerMeResponse {
  targets: { member_id: number; display_name: string }[];
  submitted: boolean;
  existing: { evaluatee_id: number; grade: "A" | "B" | "C"; comment: string | null }[];
  team_member_count: number;
}

export interface PeerStatusItem {
  evaluator_id: number;
  display_name: string;
  status: "OK" | "INVALID" | "PENDING";
}
