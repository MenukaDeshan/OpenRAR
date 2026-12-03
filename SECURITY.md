# Security Policy

## Supported Versions

| Version | Supported |
| --- | :---: |
| `0.3.x` | Yes |
| `< 0.3.0` | No |

## Built-In Security Safeguards

- **Zip-Slip Protection:** Archive extraction validates target paths to block directory traversal (`..`) and absolute path escapes.
- **Verified Auto-Updates:** Downloaded installer updates are checked against their published `SHA-256` hash before execution.
- **Per-User Installation:** OpenRAR installs under `%LOCALAPPDATA%\Programs\OpenRAR` and does not require elevated Administrator privileges.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities (such as path traversal, memory safety bugs in archive parsing, COM shell extension exploits, or updater tampering).

Instead:

1. Use **GitHub Security Advisories** (*Security -> Advisories -> Report a vulnerability*) on this repository, or contact the maintainer directly.
2. Include the affected OpenRAR version, steps to reproduce, and (if possible) a minimal sample archive or proof of concept.

You can expect an initial acknowledgement within **72 hours** and status updates until a fix is released.