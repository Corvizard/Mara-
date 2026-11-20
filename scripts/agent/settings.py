#!/usr/bin/env python3
"""Read AGENT_SETTINGS.md and act on it. Standard library only.

  settings.py show                    print all settings
  settings.py get <section.key>       print one value
  settings.py handoff-due [--hook]    is a STATUS.md handoff due? --hook: Claude Code PostToolUse mode
  settings.py sync-permissions        rewrite Claude Code / OpenCode permission rules from `autonomy`
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# autonomy key -> command prefixes it governs in harness permission rules
RULES = {
    "commit_local": ["git commit"],
    "push": ["git push"],
    "open_pr": ["gh pr create"],
    "add_dependencies": ["npm install", "pnpm add", "yarn add", "pip install", "uv add",
                         "uv pip install", "cargo add", "dotnet add package"],
    # last, so OpenCode's last-match-wins lets it override `push`
    "destructive": ["git push --force", "git push -f", "git reset --hard", "git clean -f", "rm -rf"],
}


def coerce(value):
    if value in ("true", "false"):
        return value == "true"
    return int(value) if re.fullmatch(r"-?\d+", value) else value


def load():
    """Parse the ```yaml block: sections of `key: value` lines, # comments."""
    text = (ROOT / "AGENT_SETTINGS.md").read_text()
    block = re.search(r"^```yaml\n(.*?)^```", text, re.M | re.S)
    if not block:
        sys.exit("AGENT_SETTINGS.md: no ```yaml block found")
    data, section = {}, {}
    for raw in block.group(1).splitlines():
        if raw.lstrip().startswith("#") or not raw.strip():
            continue
        key, _, value = re.sub(r"\s+#.*$", "", raw).strip().partition(":")
        if raw[0].isspace():
            section[key] = coerce(value.strip())
        else:
            section = data.setdefault(key, {})
    return data


def git(*args):
    return subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, text=True).stdout.strip()


def handoff_due(cfg):
    n = int(cfg.get("handoff", {}).get("every_n_commits", 0) or 0)
    if n <= 0:
        return False, "handoff.every_n_commits is 0 (off)"
    last = git("log", "-1", "--format=%H", "--", "docs/STATUS.md")
    count = int(git("rev-list", "--count", f"{last}..HEAD" if last else "HEAD") or 0)
    return count >= n, f"{count} commit(s) since docs/STATUS.md was last updated (threshold {n})"


def hook(cfg):
    """Claude Code PostToolUse(Bash): after a git commit, remind the agent if a handoff is due."""
    try:
        event = json.load(sys.stdin)
        if "git commit" not in event.get("tool_input", {}).get("command", ""):
            return
        due, why = handoff_due(cfg)
    except Exception:
        return  # a hook must never break the session
    if due:
        print(json.dumps({"hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "additionalContext": f"Handoff due: {why}. Update docs/STATUS.md now per AGENTS.md §5 "
                                 "and the `handoff` settings in AGENT_SETTINGS.md.",
        }}))


def write_json(path, data):
    text = json.dumps(data, indent=2) + "\n"
    if path.read_text() != text:
        path.write_text(text)
        print(f"updated {path.relative_to(ROOT)}")
    else:
        print(f"unchanged {path.relative_to(ROOT)}")


def sync_permissions(cfg):
    autonomy = cfg.get("autonomy", {})
    for key, value in autonomy.items():
        if key in RULES and value not in ("allow", "ask", "deny"):
            sys.exit(f"autonomy.{key}: '{value}' is not allow | ask | deny")
    if autonomy.get("destructive") == "allow":
        print("warning: autonomy.destructive is 'allow'; agents can force-push and rm -rf without asking")

    claude = ROOT / ".claude/settings.json"
    if claude.exists():
        data = json.loads(claude.read_text())
        perms = data.setdefault("permissions", {})
        managed = {f"Bash({p}:*)" for prefixes in RULES.values() for p in prefixes}
        for level in ("allow", "ask", "deny"):
            perms[level] = [r for r in perms.get(level, []) if r not in managed]
        for key, prefixes in RULES.items():
            if key in autonomy:
                perms[autonomy[key]] += [f"Bash({p}:*)" for p in prefixes]
        write_json(claude, data)

    opencode = ROOT / "opencode.json"
    if opencode.exists():
        data = json.loads(opencode.read_text())
        bash = data.setdefault("permission", {}).setdefault("bash", {"*": "ask"})
        managed = {f"{p}*" for prefixes in RULES.values() for p in prefixes}
        rebuilt = {k: v for k, v in bash.items() if k not in managed}
        for key, prefixes in RULES.items():
            if key in autonomy:
                rebuilt.update({f"{p}*": autonomy[key] for p in prefixes})
        data["permission"]["bash"] = rebuilt
        write_json(opencode, data)


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "show"
    cfg = load()
    if cmd == "show":
        for section, values in cfg.items():
            for key, value in values.items():
                print(f"{section}.{key} = {value}")
    elif cmd == "get" and len(sys.argv) == 3:
        section, _, key = sys.argv[2].partition(".")
        print(cfg.get(section, {}).get(key, ""))
    elif cmd == "handoff-due":
        if "--hook" in sys.argv:
            hook(cfg)
        else:
            due, why = handoff_due(cfg)
            print(("DUE: " if due else "OK: ") + why)
    elif cmd == "sync-permissions":
        sync_permissions(cfg)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
