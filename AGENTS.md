# Agent instructions

## Rebuild after every change

After every code change, rebuild the app to check it still works. Run this from the repository root:

```powershell
scripts\package.ps1
```

This builds the release executable and refreshes both deliverables in `dist\`: the portable `Sidebar PDF.exe` and the `Sidebar-PDF-Setup-<version>.exe` installer.

- Fix any compile errors or warnings before you report the change as done.
- If the script cannot replace `dist\Sidebar PDF.exe`, the app is still running. Ask the user to close it, then rerun the script.
- If Inno Setup is not installed, run `scripts\package.ps1 -PortableOnly` and say that the installer was skipped.
- When you report back, say whether the rebuild succeeded. If it failed, include the error output.
