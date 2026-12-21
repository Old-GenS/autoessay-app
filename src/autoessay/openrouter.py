"""The only code that talks to OpenRouter."""

import json
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import TypeVar

import httpx

BASE_URL = "https://openrouter.ai/api/v1"

T = TypeVar("T")

ADVICE = {
    401: "OpenRouter does not accept this key. Make a new one at https://openrouter.ai/keys",
    402: "Out of credits, or the key hit its limit. See https://openrouter.ai/credits",
    429: "Rate limited. Wait a minute and try again.",
}


class OpenRouterError(Exception):
    """A failed call, with OpenRouter's own message."""


@dataclass
class Answer:
    text: str
    model: str
    cost: float | None
    sources: list[tuple[str, str]] = field(default_factory=list)  # (url, title) from web search


class OpenRouter:
    def __init__(self, key: str, transport: httpx.BaseTransport | None = None):
        self._costs: list[float] = []
        self._http = httpx.Client(
            headers={"Authorization": f"Bearer {key}"},
            timeout=httpx.Timeout(600, connect=15),
            transport=transport,
        )

    @property
    def spent(self) -> float:
        """Dollars spent through this client, including answers that were thrown away."""
        return sum(self._costs)

    def key_info(self) -> dict:
        """Ask OpenRouter about the key. Free, and fails if the key is bad."""
        return self._call("GET", "/key")["data"]

    def ask(
        self,
        model: str,
        prompt: str,
        system: str | None = None,
        tools: list[dict] | None = None,
        schema: dict | None = None,
    ) -> Answer:
        messages = [{"role": "system", "content": system}] if system else []
        messages.append({"role": "user", "content": prompt})
        body = {"model": model, "messages": messages}
        if tools:
            body["tools"] = tools
        if schema:
            json_schema = {"name": "answer", "strict": True, "schema": schema}
            body["response_format"] = {"type": "json_schema", "json_schema": json_schema}
            body["provider"] = {"require_parameters": True}
        reply = self._call("POST", "/chat/completions", body)

        cost = (reply.get("usage") or {}).get("cost")
        self._costs.append(cost or 0)

        choices = reply.get("choices") or [{}]
        # A model can fail part way through, and that arrives with HTTP 200.
        if choices[0].get("error"):
            raise _error(choices[0]["error"])
        message = choices[0].get("message") or {}
        text = message.get("content") or ""
        if not text.strip():
            reason = choices[0].get("finish_reason")
            raise OpenRouterError(f"{model} sent an empty answer (finish_reason: {reason})")
        if choices[0].get("finish_reason") == "length":
            raise OpenRouterError(f"{model} was cut off before it finished its answer")
        sources = {}
        for note in message.get("annotations") or []:
            cited = note.get("url_citation") or {}
            if cited.get("url"):
                sources.setdefault(cited["url"], cited.get("title") or cited["url"])
        return Answer(text, reply.get("model", model), cost, list(sources.items()))

    def ask_json(self, model: str, prompt: str, schema: dict, read: Callable[[dict], T]) -> T:
        """Ask for JSON and return read(reply). Some providers ignore the schema, so ask twice."""
        for attempt in (1, 2):
            text = self.ask(model, prompt, schema=schema).text
            try:
                return read(json.loads(text))
            except (ValueError, KeyError, TypeError) as error:
                if attempt == 2:
                    raise OpenRouterError(
                        f"{model} answered in the wrong format twice: {text[:300]}"
                    ) from error

    def _call(self, method: str, path: str, body: dict | None = None) -> dict:
        try:
            response = self._http.request(method, BASE_URL + path, json=body)
        except httpx.HTTPError as error:
            raise OpenRouterError(f"Could not reach OpenRouter: {error!r}") from error
        try:
            reply = response.json()
        except ValueError:
            reply = None
        if not isinstance(reply, dict):
            raise OpenRouterError(f"HTTP {response.status_code}, not JSON: {response.text[:300]}")
        if reply.get("error"):
            raise _error(reply["error"])
        if response.is_error:
            raise OpenRouterError(f"HTTP {response.status_code}: {response.text[:300]}")
        return reply


def _error(error: dict) -> OpenRouterError:
    code = error.get("code")
    text = f"OpenRouter error {code}: {error.get('message')}"
    return OpenRouterError(f"{text}\n{ADVICE[code]}" if code in ADVICE else text)
