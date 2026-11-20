# Single entry point for every agent and human. Run `just` to list recipes.
# Intake (docs/procedures/intake.md) replaces these placeholders with real commands.
# Placeholders fail on purpose so "not configured" is never mistaken for "passing".

default:
    @just --list

# Install dependencies and toolchain
setup:
    @echo "setup: not configured yet (see docs/PROJECT.md)" && exit 1

# Build the project / mod
build:
    @echo "build: not configured yet" && exit 1

# Run all tests
test:
    @echo "test: not configured yet" && exit 1

# Format check + lint + typecheck
lint:
    @echo "lint: not configured yet" && exit 1

# Run the app, or launch the target with the mod
run *args:
    @echo "run: not configured yet" && exit 1

# Everything CI runs; must pass before work is called done
check: lint test

# Is a STATUS.md handoff due? (handoff.every_n_commits in AGENT_SETTINGS.md)
handoff-due:
    @python3 -I scripts/agent/settings.py handoff-due

# Apply AGENT_SETTINGS.md `autonomy` to Claude Code / OpenCode permissions
agent-sync:
    @python3 -I scripts/agent/settings.py sync-permissions

# Show all agent settings
agent-settings:
    @python3 -I scripts/agent/settings.py show

# Search the shared knowledge base before solving a problem
kb-search *terms:
    @python3 -I ~/AI_BASE/knowledge/kb.py search {{terms}}

# Create a new knowledge-base topic
kb-new *topic:
    @python3 -I ~/AI_BASE/knowledge/kb.py new "{{topic}}"

# Find knowledge worth importing from another project
kb-harvest dir:
    @python3 -I ~/AI_BASE/knowledge/kb.py harvest "{{dir}}"

# Rebuild knowledge/INDEX.md after editing topics
kb-index:
    @python3 -I ~/AI_BASE/knowledge/kb.py index
