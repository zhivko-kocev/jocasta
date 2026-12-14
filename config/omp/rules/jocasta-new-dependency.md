---
description: A new dependency is asked for first
condition: '\b(bun|npm|pnpm|yarn) (add|install) +[^-\s]|\bcargo add\b|\b(pip|uv pip) install +[^-\s]|\bgo get\b'
scope: tool:bash
---
This adds a dependency. Use what is installed or the standard library when a few lines do it. When the task needs the package, say which and why in one line and ask before installing it.
