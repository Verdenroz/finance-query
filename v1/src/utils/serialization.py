import json
import math
from collections.abc import Callable
from datetime import date, time
from enum import Enum
from typing import Any


def dumps(obj: Any, default: Callable[[Any], Any] | None = None) -> bytes:
    """
    Serialize to compact UTF-8 JSON.

    Enums are written as their value, dates and times as ISO 8601 and non-finite floats as null.
    Non-string dict keys raise TypeError. Other unsupported types go through ``default``.
    """
    return json.dumps(_to_json_types(obj, default), ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def loads(data: str | bytes) -> Any:
    """Parse JSON, rejecting the NaN and Infinity literals that the JSON spec does not allow"""
    return json.loads(data, parse_constant=_reject_constant)


def _reject_constant(constant: str) -> None:
    raise json.JSONDecodeError(f"{constant} is not valid JSON", constant, 0)


def _to_json_types(obj: Any, default: Callable[[Any], Any] | None) -> Any:
    # before the str and int checks, so str and int enums are unwrapped too
    if isinstance(obj, Enum):
        return _to_json_types(obj.value, default)
    if obj is None or isinstance(obj, str | int):
        return obj
    if isinstance(obj, float):
        return obj if math.isfinite(obj) else None
    if isinstance(obj, dict):
        # json.dumps would silently stringify int, float, bool and None keys
        if not all(type(key) is str for key in obj):
            raise TypeError("Dict key must be str")
        return {key: _to_json_types(value, default) for key, value in obj.items()}
    if isinstance(obj, list | tuple):
        return [_to_json_types(item, default) for item in obj]
    if isinstance(obj, date | time):
        return obj.isoformat()
    if default is None:
        raise TypeError(f"Type is not JSON serializable: {type(obj).__name__}")
    return _to_json_types(default(obj), default)
