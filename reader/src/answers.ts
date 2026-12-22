// How the resident answers a request: JSON, and a failure by its code with what it says.

export function json(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

export function failure(code: string, error: string, status: number): Response {
  return json({ code, error }, status);
}
