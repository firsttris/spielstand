/** What the backend (`main.py`) answers; `status` is `spielstand-agent status --json`. */

export type Head = { deviceName?: string; device: string; createdAt: string };

export type Conflict = { game: string; title: string | null; mineAt: string | null; theirs: Head };

export type Status = {
  device: string;
  server: string;
  online: boolean;
  games: number;
  pending: number;
  conflicts: Conflict[];
};

export type Problem = "missing" | "old" | "timeout" | "failed";

export type Answer = { ok: boolean; problem: Problem | null; text: string };

export type StatusAnswer = Answer & { status?: Status };

export type Keep = "mine" | "theirs";
