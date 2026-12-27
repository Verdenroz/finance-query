import json
from datetime import UTC, date, datetime, time
from unittest.mock import MagicMock

import pytest

from src.models import Index
from src.models.financials import Frequency
from src.utils import serialization
from src.utils.cache import RedisCacheHandler
from src.utils.market import MarketStatus


class TestSerialization:
    def test_dumps_returns_compact_utf8_bytes(self):
        assert serialization.dumps({"name": "Nestlé", "tags": ("a", 1, True, None)}) == '{"name":"Nestlé","tags":["a",1,true,null]}'.encode()

    @pytest.mark.parametrize(
        "value, expected",
        [
            (datetime(2024, 3, 1, 9, 30), b'"2024-03-01T09:30:00"'),
            (datetime(2024, 3, 1, 9, 30, 0, 5, tzinfo=UTC), b'"2024-03-01T09:30:00.000005+00:00"'),
            (date(2024, 3, 1), b'"2024-03-01"'),
            (time(9, 30), b'"09:30:00"'),
            (Index.GSPC, f'"{Index.GSPC.value}"'.encode()),
            (Frequency.ANNUAL, b'"annual"'),
            (MarketStatus.EARLY_CLOSE, b'"Early Close"'),
        ],
    )
    def test_dumps_native_types(self, value, expected):
        assert serialization.dumps(value) == expected

    def test_dumps_writes_non_finite_floats_as_null(self):
        value = [float("nan"), float("inf"), float("-inf"), 1.5]
        assert serialization.dumps({"value": value}) == b'{"value":[null,null,null,1.5]}'

    def test_dumps_converts_default_result(self):
        assert serialization.dumps(object(), default=lambda _: {"value": float("nan")}) == b'{"value":null}'

    @pytest.mark.parametrize("key", [1, 1.5, True, None, Frequency.ANNUAL])
    def test_dumps_rejects_non_str_keys(self, key):
        with pytest.raises(TypeError):
            serialization.dumps({key: "value"})

    def test_dumps_rejects_unsupported_types(self):
        with pytest.raises(TypeError):
            serialization.dumps({1, 2})

    @pytest.mark.parametrize("data", ['{"a":[1,"é"]}', '{"a":[1,"é"]}'.encode()])
    def test_loads(self, data):
        assert serialization.loads(data) == {"a": [1, "é"]}

    @pytest.mark.parametrize("data", ["NaN", "[Infinity]", "-Infinity", "not json"])
    def test_loads_rejects_invalid_json(self, data):
        with pytest.raises(json.JSONDecodeError):
            serialization.loads(data)

    def test_cached_values_are_gzipped_bytes(self):
        handler = RedisCacheHandler(expire=60, market_closed_expire=300, market_schedule=MagicMock())
        stored = handler.serialize_data({"date": date(2024, 3, 1), "value": float("nan")})
        assert isinstance(stored, bytes)
        assert handler.deserialize_data(stored) == {"date": "2024-03-01", "value": None}
