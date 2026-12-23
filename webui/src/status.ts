export const WORKER = "/data/adb/modules/earkey_control/bin/earkey-worker";

export const OPERATIONS = [
  "status",
  "enroll usb",
  "enroll jack",
  "report",
  "enable",
  "disable",
  "pause",
  "resume",
  "disable-next-boot",
  "enable-next-boot",
  "clear-latch",
] as const;
export type Operation = (typeof OPERATIONS)[number];

export const GROUPS = [
  "center",
  "volume-up",
  "volume-down",
  "tracks",
  "assistant",
  "call",
  "other",
] as const;
export type GroupName = (typeof GROUPS)[number];

export type Status = Map<string, string[]>;

export type State =
  | "Inactive"
  | "Waiting for earphones"
  | "Discovering"
  | "Ready"
  | "Active"
  | "Unsupported"
  | "Fault";

export interface Description {
  state: State;
  reason: string;
  action?: Operation;
  actionLabel?: string;
}

export interface Control {
  name: GroupName;
  effects: string[];
}

/** Parses `key=value` lines; repeated keys keep every value in order. */
export function parse(text: string): Status {
  const status: Status = new Map();
  for (const line of text.split("\n")) {
    const at = line.indexOf("=");
    if (at <= 0) continue;
    const key = line.slice(0, at);
    const values = status.get(key) ?? [];
    values.push(line.slice(at + 1));
    status.set(key, values);
  }
  return status;
}

export function first(status: Status, key: string): string | undefined {
  return status.get(key)?.[0];
}

function runtime(status: Status, key: string, field: string): string | undefined {
  const prefix = `${field}=`;
  return status
    .get(key)
    ?.find((line) => line.startsWith(prefix))
    ?.slice(prefix.length);
}

export function workerState(status: Status): string | undefined {
  return runtime(status, "worker", "state");
}

export function activeGeneration(status: Status): string {
  return activeReport(status)?.[1] ?? "0";
}

export function supervisor(status: Status, field: string): string | undefined {
  return runtime(status, "supervisor", field);
}

/** The saved last failure, which survives a restart, or the running service's last fault. */
export function lastFailure(status: Status): string {
  const field = (name: string) => runtime(status, "last_failure", name);
  const fault = field("fault");
  if (!fault) return supervisor(status, "last_fault") ?? "unknown";
  const time = Number(field("time"));
  const when = time > 0 ? `, ${new Date(time * 1000).toLocaleString()}` : "";
  return `${fault}${when} (worker: ${field("worker_state") ?? "none"})`;
}

export interface Input {
  name: string;
  state: string;
}

/** The name in an enrollment ID, with how the earphones connect. */
export function accessoryName(id: string): string {
  const usb = id.match(/^usb:(?:[^:]*:){5}(.+)$/)?.[1];
  const jack = id.match(/^jack:(?:[^:]*:){3}(.+)$/)?.[1];
  return usb ? `${usb} (Type-C)` : jack ? `${jack} (3.5 mm)` : id;
}

/** What each enrolled input is doing; the worker lists them only when there are several. */
export function inputs(status: Status): Input[] {
  return (status.get("worker") ?? []).flatMap((line) => {
    const match = line.match(/^input=([^|]*)\|(.+)$/);
    return match ? [{ state: match[1], name: accessoryName(match[2]) }] : [];
  });
}

/** One line per enrolled accessory, with its state when the service reports it. */
export function accessories(status: Status): string[] {
  const running = supervisor(status, "phase") === "Running";
  const known = running ? inputs(status) : [];
  return (status.get("accessory") ?? []).map((id) => {
    const name = accessoryName(id);
    const input = known.find((entry) => entry.name === name);
    if (!input) return name;
    return `${name}: ${input.state === "active" ? "Blocking." : waiting(input.state).reason}`;
  });
}

/** Presses hidden from Android since the earphones connected, as `Center 3, Volume Up 0`. */
export function blockedPresses(status: Status): string {
  const counts = activeReport(status) && runtime(status, "worker", "blocked_presses");
  if (!counts) return "none reported";
  return counts
    .split(",")
    .map((entry) => {
      const [group, count] = entry.split(":");
      return `${GROUP_FROM_STATUS[group] ? label(GROUP_FROM_STATUS[group]) : group} ${count}`;
    })
    .join(", ");
}

function activeReport(status: Status): RegExpMatchArray | null {
  const phase = supervisor(status, "phase");
  if (phase !== "Running" && !phase?.startsWith("Stopping ")) return null;
  const active = workerState(status)?.match(/^active:generation=([1-9]\d*):blocked=(.+)$/);
  return active && active[1] === runtime(status, "worker", "active_generation") ? active : null;
}

export function controls(status: Status): Control[] {
  const found: Control[] = [];
  for (const line of status.get("control") ?? []) {
    const at = line.indexOf(":");
    const name = line.slice(0, at) as GroupName;
    if (at > 0 && GROUPS.includes(name) && !found.some((c) => c.name === name)) {
      found.push({ name, effects: line.slice(at + 1).split("|").filter(Boolean) });
    }
  }
  return found;
}

const GROUP_FROM_STATUS: Record<string, GroupName> = {
  Center: "center",
  VolumeUp: "volume-up",
  VolumeDown: "volume-down",
  Tracks: "tracks",
  Assistant: "assistant",
  Call: "call",
  Other: "other",
};

/** The saved blocked groups of all profiles; each earphone input blocks those it has. */
export function savedGroups(status: Status): GroupName[] {
  const saved = (status.get("profile_blocked_groups") ?? []).flatMap((value) => value.split(","));
  return GROUPS.filter((name) => saved.some((group) => GROUP_FROM_STATUS[group] === name));
}

export function label(name: GroupName): string {
  return {
    center: "Center",
    "volume-up": "Volume Up",
    "volume-down": "Volume Down",
    tracks: "Tracks",
    assistant: "Assistant",
    call: "Call",
    other: "Other",
  }[name];
}

/** One user-facing state with a reason and, when one exists, the recovery operation. */
/** The state to show, with a reminder while newly added earphones are not in the saved settings. */
export function describe(status: Status | null): Description {
  const description = describeSaved(status);
  const count = (key: string) => Number((status && first(status, key)) ?? 0);
  const unsaved = count("profiles") > 0 && count("enrollments") > count("profiles");
  return unsaved
    ? { ...description, reason: `${description.reason} Press Save to include the earphones you added.` }
    : description;
}

function describeSaved(status: Status | null): Description {
  if (!status) {
    return { state: "Unsupported", reason: "Open this page from your root manager." };
  }
  const failed = (key: string) => first(status, key)?.startsWith("error:");
  if (!status.has("enrollments") || failed("enrollments") || failed("policy")) {
    return { state: "Fault", reason: "The saved settings could not be read." };
  }
  const phase = supervisor(status, "phase");
  if (phase?.startsWith("Unsafe(")) {
    return { state: "Fault", reason: "The service could not confirm release. Use the recovery controls." };
  }
  if (first(status, "enrollments") === "0") {
    return {
      state: "Inactive",
      reason: "Connect your earphones, then add them below.",
    };
  }
  if (first(status, "restart_latch") === "true") {
    return {
      state: "Fault",
      reason: "The restart limit was reached. Clear the failure stop to try again.",
      action: "clear-latch",
      actionLabel: "Clear and restart",
    };
  }
  const bootOff = first(status, "stay_inactive") === "true" || first(status, "boot_disabled") === "true";
  if (bootOff || first(status, "paused") === "true") {
    if (phase === "Starting" || phase === "Running" || phase?.startsWith("Stopping ")) {
      return { state: "Discovering", reason: "Waiting for the service to release the earphone buttons." };
    }
    if (!phase?.startsWith("Inactive(") && phase !== "Latched") {
      return { state: "Fault", reason: "The off setting is saved. Release has yet to be confirmed." };
    }
    return bootOff
      ? { state: "Inactive", reason: "Kept off, including after reboot.", action: "enable-next-boot", actionLabel: "Allow blocking again" }
      : { state: "Inactive", reason: "Paused. Earphone buttons work normally.", action: "resume", actionLabel: "Resume" };
  }
  const active = activeReport(status);
  if (active) {
    const blocked = active[2] === "none" ? [] : active[2].split(",");
    if (blocked.length === 0) {
      return { state: "Ready", reason: "Earphones connected. Nothing is blocked." };
    }
    const names = blocked.map((g) => (GROUP_FROM_STATUS[g] ? label(GROUP_FROM_STATUS[g]) : g));
    const saved = first(status, "saved_generation");
    const pending = saved && saved !== active[1] ? ` Saved settings ${saved} are pending.` : "";
    const problems = inputs(status)
      .filter((input) => input.state !== "active")
      .map((input) => ({ name: input.name, ...waiting(input.state) }))
      .filter((input) => input.state === "Unsupported" || input.state === "Fault")
      .map((input) => ` ${input.name}: ${input.reason}`);
    return { state: "Active", reason: `Blocking ${names.join(", ")}.${pending}${problems.join("")}` };
  }
  if (savedGroups(status).length === 0) {
    return { state: "Inactive", reason: "Choose the controls to block, then save your settings." };
  }
  if (first(status, "enabled") !== "true") {
    return { state: "Inactive", reason: "Blocking is off.", action: "enable", actionLabel: "Turn blocking on" };
  }
  if (!phase) {
    return { state: "Fault", reason: "The background service is unavailable. Reboot to start it." };
  }
  if (phase !== "Running") {
    return { state: "Discovering", reason: "Waiting for the background service." };
  }
  return waiting(workerState(status) ?? "");
}

/** Why an input is not being blocked at the moment. */
function waiting(state: string): Description {
  switch (state) {
    case "needs_block_all":
      return {
        state: "Unsupported",
        reason: "This phone has a special button layout for these earphones. Choose Block all to use EarKey with them.",
      };
    case "waiting_accessory":
    case "disconnected":
      return { state: "Waiting for earphones", reason: "Not connected." };
    case "not_neutral":
      return { state: "Discovering", reason: "Release the earphone buttons you allow." };
    case "grab_conflict":
      return { state: "Fault", reason: "Another app is holding the earphones." };
    case "":
    case "disabled":
    case "discovering":
    case "recovery_inactive":
    case "resync":
    case "stopped":
      return { state: "Discovering", reason: "Applying the saved settings." };
    case "refused:Ambiguous":
      return { state: "Fault", reason: "Two identical earphones are connected. Disconnect one." };
    case "refused:ChangedCapabilities":
      return { state: "Fault", reason: "These earphones changed since you added them. Add them again." };
    default:
      return { state: "Fault", reason: `Worker reported: ${state}` };
  }
}

/** Builds a fixed command line; only allowlisted operations and group names reach the shell. */
export function command(operation: Operation): string {
  if (!OPERATIONS.includes(operation)) throw new Error("operation not allowed");
  return `${WORKER} ${operation}`;
}

export function applyCommand(groups: readonly string[] | "block-all", enable: boolean): string {
  let selection: string;
  if (groups === "block-all") {
    selection = "block-all";
  } else {
    if (groups.some((g) => !GROUPS.includes(g as GroupName)) || new Set(groups).size !== groups.length) {
      throw new Error("group not allowed");
    }
    selection = groups.length === 0 ? "passthrough" : groups.join(",");
  }
  return `${WORKER} apply ${selection} ${enable ? "enable" : "disable"}`;
}

/** Explains a failed enrollment by the input that came closest to qualifying. */
function refusal(jack: boolean, value: string): string {
  if (value === "error:AmbiguousCandidates") {
    return "Two identical earphones are connected. Disconnect one and try again.";
  }
  const reasons = value.match(/^error:NoCandidate\("(.*)"\)$/)?.[1].split(",");
  if (!reasons) return value;
  const found = (...names: string[]) => reasons.some((entry) => names.includes(entry.split("=")[1]));
  const mixed = found("event_types", "misc", "properties", "name", "no_buttons", "other_keys");
  if (jack) {
    return mixed
      ? "this phone reports the 3.5 mm buttons together with plug detection. Blocking them would break headset detection, so nothing was changed."
      : "this phone has no separate input for 3.5 mm buttons, so EarKey cannot block them.";
  }
  if (mixed) {
    return "these earphones mix their buttons with other controls. Blocking them could affect more than the buttons, so nothing was changed.";
  }
  if (found("no_audio")) return "a USB device is connected, but it has no audio. Connect your earphones.";
  return "no Type-C earphones with buttons were found. If they are connected, they may be analog. Try Add 3.5 mm jack.";
}

/** A control reply acknowledges a save or enrollment. Activation comes from status. */
export function result(operation: string, output: string): { ok: boolean; text: string; generation?: string } {
  const value = first(parse(output), operation.split(" ")[0]);
  if (value === undefined) return { ok: false, text: output.trim() || "No response." };
  if (operation.startsWith("enroll")) {
    const ok = /^ok:enrolled:.+$/.test(value);
    return { ok, text: ok ? value : refusal(operation === "enroll jack", value) };
  }
  const generation = value.match(/^ok:saved_generation:([1-9]\d*)$/)?.[1];
  return generation ? { ok: true, text: value, generation } : { ok: false, text: value };
}
