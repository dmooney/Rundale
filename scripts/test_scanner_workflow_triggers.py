"""A vulnerability scanner must run when its own ignore list changes (#2491)."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import yaml

ROOT = Path(__file__).resolve().parents[1]
WORKFLOWS = ROOT / ".github" / "workflows"


def triggers(workflow: str) -> dict[str, Any]:
    document = yaml.safe_load((WORKFLOWS / workflow).read_text(encoding="utf-8"))
    # PyYAML parses the bare key `on` as boolean True.
    return document.get("on", document.get(True))


def test_cargo_audit_runs_when_its_ignore_list_changes() -> None:
    config = "limerick/.cargo/audit.toml"
    assert (ROOT / config).is_file()
    on = triggers("audit.yml")
    for event in ("pull_request", "push"):
        assert config in on[event]["paths"], event


def test_osv_scanner_runs_for_every_pull_request_and_push() -> None:
    # Without path filters, every osv-scanner.toml change triggers the scan.
    on = triggers("osv-scanner.yml")
    for event in ("pull_request", "push"):
        assert "paths" not in on[event], event
        assert "paths-ignore" not in on[event], event
    assert list(ROOT.glob("**/osv-scanner.toml"))
