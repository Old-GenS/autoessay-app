import json

import httpx
import pytest

from autoessay.openrouter import OpenRouter, OpenRouterError


def client(status, body, seen=None):
    def handle(request):
        if seen is not None:
            seen.append(request)
        if isinstance(body, str):
            return httpx.Response(status, text=body)
        return httpx.Response(status, json=body)

    return OpenRouter("k", transport=httpx.MockTransport(handle))


def test_sends_the_documented_request_and_reads_the_answer():
    seen = []
    reply = {"model": "m/x", "choices": [{"message": {"content": "Hi"}}], "usage": {"cost": 0.1}}
    answer = client(200, reply, seen).ask("m/x", "Hello", system="Be brief")
    assert (answer.text, answer.model, answer.cost) == ("Hi", "m/x", 0.1)
    assert str(seen[0].url) == "https://openrouter.ai/api/v1/chat/completions"
    assert seen[0].headers["authorization"] == "Bearer k"
    assert [m["role"] for m in json.loads(seen[0].content)["messages"]] == ["system", "user"]


@pytest.mark.parametrize(
    "status, body, expected",
    [
        (401, {"error": {"code": 401, "message": "User not found."}}, "does not accept this key"),
        (402, {"error": {"code": 402, "message": "No credits"}}, "Out of credits"),
        (200, {"error": {"code": 502, "message": "Model down"}}, "Model down"),
        (200, {"choices": [{"error": {"code": 502, "message": "Died"}}]}, "Died"),
        (200, {"choices": [{"message": {"content": None}, "finish_reason": "length"}]}, "length"),
        (502, "<html>bad gateway</html>", "HTTP 502"),
    ],
)
def test_every_failure_says_what_went_wrong(status, body, expected):
    with pytest.raises(OpenRouterError, match=expected):
        client(status, body).ask("m/x", "Hello")
