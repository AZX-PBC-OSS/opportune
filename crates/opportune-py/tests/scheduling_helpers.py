"""Shared builders and response helpers for scheduling and preset tests."""

from collections.abc import Sequence

from opportune import Block, Response


def block(span: tuple[str, str], tags: Sequence[str] = (), *, key: str | None = None) -> Block:
    """Build a busy calendar block with optional tags and event key."""
    return Block(span=span, tags=list(tags), event_key=key)


def reasons_at(response: Response, start: str) -> list[tuple[str | None, str, str | None]]:
    """Return `(participant, code, rule)` for every exclusion at `start`."""
    for excluded in response.excluded:
        if excluded.start == start:
            return [(reason.participant, reason.code, reason.rule) for reason in excluded.reasons]
    raise AssertionError(f"the response excludes no start at {start}")
