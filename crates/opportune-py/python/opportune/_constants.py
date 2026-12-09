"""The constants the native extension owns: the marker names and the schema version.

The native extension owns the values: the marker names are part of the stored format,
so a caller that reads tags and event keys back out of Graph or Google reads them from
one place rather than from a copy in each adapter module that could drift, and the
schema version is what the upgrade helpers read.
"""

import opportune._opportune as _native

MARKER_TAGS: str = _native.MARKER_TAGS
"""The extended property a caller's own space-separated tags are read from."""

MARKER_EVENT_KEY: str = _native.MARKER_EVENT_KEY
"""The extended property carrying a caller's own event key."""

SCHEMA_VERSION: int = _native.SCHEMA_VERSION
"""The request/answer schema version this build reads and writes.

It is the version the upgrade helpers accept, and the one a response's
``meta.schema`` carries, so a store keeps the number beside a document rather than
hardcoding it.
"""
