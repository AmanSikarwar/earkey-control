import assert from "node:assert/strict";
import test from "node:test";
import { accessories, activeGeneration, applyCommand, blockedPresses, command, controls, describe, lastFailure, parse, result, savedGroups } from "../dist/status.js";

const W = "/data/adb/modules/earkey_control/bin/earkey-worker";
const base = `enrollments=1
accessory=usb:0020:0b21:0201:0100:3:Generic Xiaomi Type-C Earphones 1
control=center:Play or pause|Change track
control=volume-up:Raise volume
control=volume-down:Lower volume
stay_inactive=false
saved_generation=4
enabled=true
paused=false
boot_disabled=false
restart_latch=false
profiles=1
profile_blocked_groups=Center
worker=state=active:generation=4:blocked=Center
worker=active_generation=4
supervisor=phase=Running
supervisor=failures=0
supervisor=last_fault=none
`;
const edit = (text, key, value) => text.replace(new RegExp(`^${key}=.*$`, "m"), `${key}=${value}`);

test("status states, reasons and recovery actions", () => {
  assert.deepEqual(describe(null).state, "Unsupported");
  assert.deepEqual(describe(parse(base)), { state: "Active", reason: "Blocking Center." });
  assert.match(describe(parse("enrollments=0\n")).reason, /add them below/);
  assert.equal(describe(parse("enrollments=1\npolicy=error:Io\n")).state, "Fault");
  assert.equal(describe(parse(edit(base, "restart_latch", "true"))).action, "clear-latch");
  const stopped = edit(base, "supervisor", "phase=Inactive(Paused)");
  assert.equal(describe(parse(edit(stopped, "stay_inactive", "true"))).action, "enable-next-boot");
  assert.equal(describe(parse(edit(stopped, "paused", "true"))).action, "resume");
  const disabled = edit(edit(base, "enabled", "false"), "worker", "state=disabled");
  assert.equal(describe(parse(disabled)).action, "enable");
  assert.equal(describe(parse(edit(base, "worker", "state=waiting_accessory"))).state, "Waiting for earphones");
  assert.equal(describe(parse(edit(base, "worker", "state=needs_block_all"))).state, "Unsupported");
  assert.equal(describe(parse(edit(base, "worker", "state=disabled"))).state, "Discovering");
  assert.equal(describe(parse(edit(base, "worker", "state=active:generation=4:blocked=none"))).state, "Ready");
  assert.equal(describe(parse(edit(base, "worker", "state=fault:Stalled"))).reason, "Worker reported: fault:Stalled");
  assert.equal(describe(parse(base.replace(/^supervisor=.*\n/gm, ""))).state, "Fault");
});

test("several earphones each show their own state", () => {
  const jack = "jack:0000:0000:0000:Card: Button Jack";
  const usb = "usb:0020:0b21:0201:0100:3:Generic Xiaomi Type-C Earphones 1";
  const two = `${edit(base, "enrollments", "2").replace("profiles=1", "profiles=2")}accessory=${jack}\n`;
  const inputs = (state) => parse(`${two}worker=input=active|${jack}\nworker=input=${state}|${usb}\n`);
  assert.deepEqual(accessories(inputs("waiting_accessory")), [
    "Generic Xiaomi Type-C Earphones 1 (Type-C): Not connected.",
    "Card: Button Jack (3.5 mm): Blocking.",
  ]);
  assert.deepEqual(describe(inputs("waiting_accessory")).reason, "Blocking Center.");
  assert.match(describe(inputs("needs_block_all")).reason, /^Blocking Center\. Generic .* \(Type-C\): .*Choose Block all/);
  assert.deepEqual(accessories(parse(base)), ["Generic Xiaomi Type-C Earphones 1 (Type-C)"]);
  assert.match(describe(parse(edit(base, "enrollments", "2"))).reason, /Press Save to include/);
});

test("saved generation and confirmed active generation are independent", () => {
  const pending = parse(edit(base, "saved_generation", "5"));
  assert.equal(activeGeneration(pending), "4");
  assert.deepEqual(describe(pending), { state: "Active", reason: "Blocking Center. Saved settings 5 are pending." });
  const inconsistent = parse(base.replace("worker=active_generation=4", "worker=active_generation=5"));
  assert.equal(activeGeneration(inconsistent), "0");
  assert.equal(describe(parse(edit(base, "supervisor", "phase=Starting"))).state, "Discovering");
  const pause = edit(base, "paused", "true");
  assert.equal(describe(parse(pause)).state, "Discovering");
  assert.equal(describe(parse(edit(pause, "supervisor", "phase=Stopping { cause: Paused, forced: false }"))).state, "Discovering");
  const stopped = parse(edit(pause, "supervisor", "phase=Inactive(Paused)"));
  assert.equal(describe(stopped).state, "Inactive");
  assert.equal(activeGeneration(stopped), "0");
  assert.equal(describe(parse(edit(pause, "supervisor", "phase=Unsafe(StopUnconfirmed)"))).state, "Fault");
});

test("measured controls and saved groups", () => {
  const s = parse(base);
  assert.deepEqual(controls(s).map((c) => c.name), ["center", "volume-up", "volume-down"]);
  assert.deepEqual(controls(s)[0].effects, ["Play or pause", "Change track"]);
  assert.deepEqual(controls(parse("control=mic:x\ncontrol=center\n")), []);
  assert.deepEqual(savedGroups(s), ["center"]);
  assert.deepEqual(savedGroups(parse("profile_blocked_groups=Center,VolumeUp,VolumeDown")), [
    "center", "volume-up", "volume-down",
  ]);
  const two = parse("profile_blocked_groups=VolumeUp,Other\nprofile_blocked_groups=Center,VolumeUp\n");
  assert.deepEqual(savedGroups(two), ["center", "volume-up", "other"]);
});

test("the saved failure outlives the running service's last fault", () => {
  assert.equal(lastFailure(parse(base)), "none");
  assert.equal(lastFailure(parse(`${base}last_failure=none\n`)), "none");
  const saved = `${base}last_failure=time=1797834083\nlast_failure=fault=ProgressStalled\nlast_failure=failures=3\nlast_failure=worker_state=active:generation=4:blocked=Center\n`;
  const when = new Date(1797834083000).toLocaleString();
  assert.equal(lastFailure(parse(saved)), `ProgressStalled, ${when} (worker: active:generation=4:blocked=Center)`);
  assert.equal(describe(parse(saved)).state, "Active");
});

test("blocked presses are shown only for the running session", () => {
  const counted = `${base}worker=blocked_presses=Center:3,VolumeUp:0\n`;
  assert.equal(blockedPresses(parse(counted)), "Center 3, Volume Up 0");
  assert.equal(blockedPresses(parse(base)), "none reported");
  assert.equal(blockedPresses(parse(edit(counted, "supervisor", "phase=Inactive(Paused)"))), "none reported");
});

test("commands are allowlisted", () => {
  assert.equal(command("pause"), `${W} pause`);
  assert.throws(() => command("status; reboot"));
  assert.equal(applyCommand("block-all", true), `${W} apply block-all enable`);
  assert.equal(applyCommand(["center", "volume-down"], false), `${W} apply center,volume-down disable`);
  assert.equal(applyCommand([], true), `${W} apply passthrough enable`);
  assert.throws(() => applyCommand(["center;reboot"], true));
  assert.throws(() => applyCommand(["center", "center"], true));
});

test("operation results", () => {
  assert.deepEqual(result("apply", "apply=ok:saved_generation:5\n"), { ok: true, text: "ok:saved_generation:5", generation: "5" });
  assert.equal(result("apply", "apply=ok:saved_generation:18446744073709551615\n").generation, "18446744073709551615");
  assert.equal(result("apply", "apply=ok:active\n").ok, false);
  assert.equal(result("pause", "pause=error:Store(Stale)\n").ok, false);
  assert.equal(result("enroll usb", "enroll=ok:enrolled:usb:0020:0b21:0201:0100:3:Generic Xiaomi Type-C Earphones 1\n").ok, true);
  const refused = (kind, reasons) => result(`enroll ${kind}`, `enroll=error:NoCandidate("${reasons}")\n`);
  assert.match(refused("usb", "event0=not_usb,event1=virtual").text, /no Type-C earphones/);
  assert.match(refused("usb", "event0=not_usb,event1=other_keys").text, /mix their buttons/);
  assert.match(refused("usb", "event0=not_usb,event1=no_audio").text, /no audio/);
  assert.match(refused("jack", "event0=not_jack,event1=event_types").text, /plug detection/);
  assert.match(refused("jack", "event0=not_jack").text, /no separate input/);
  assert.equal(refused("jack", "event0=not_jack").ok, false);
  assert.match(result("enroll usb", "enroll=error:AmbiguousCandidates\n").text, /identical/);
  assert.deepEqual(result("enroll usb", "sh: not found\n"), { ok: false, text: "sh: not found" });
});
