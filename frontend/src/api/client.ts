export class ApiError extends Error {
  status: number;
  code: string;
  details?: Record<string, unknown>;

  constructor(
    status: number,
    code: string,
    message: string,
    details?: Record<string, unknown>,
  ) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

async function handleResponse<T>(res: Response, skipAuthRedirect = false): Promise<T> {
  if (res.status === 204) {
    return undefined as T;
  }
  const text = await res.text();
  const data = text ? JSON.parse(text) : null;

  if (!res.ok) {
    if (res.status === 401 && !skipAuthRedirect && window.location.pathname !== "/login" && window.location.pathname !== "/signup") {
      window.location.href = "/login";
    }
    const errObj = data?.error;
    throw new ApiError(
      res.status,
      errObj?.code ?? "UNKNOWN_ERROR",
      errObj?.message ?? `요청 실패 (HTTP ${res.status})`,
      errObj?.details,
    );
  }
  return data as T;
}

export async function apiRequest<T>(
  path: string,
  options: RequestInit = {},
  skipAuthRedirect = false,
): Promise<T> {
  const headers: Record<string, string> = {
    ...(options.body instanceof FormData ? {} : { "Content-Type": "application/json" }),
    ...(options.headers as Record<string, string> | undefined),
  };

  const res = await fetch(`/api${path}`, {
    ...options,
    credentials: "include",
    headers,
  });
  return handleResponse<T>(res, skipAuthRedirect);
}

export const api = {
  get: <T>(path: string, skipAuthRedirect = false) =>
    apiRequest<T>(path, { method: "GET" }, skipAuthRedirect),
  post: <T>(path: string, body?: unknown, skipAuthRedirect = false) =>
    apiRequest<T>(
      path,
      {
        method: "POST",
        body: body !== undefined ? JSON.stringify(body) : undefined,
      },
      skipAuthRedirect,
    ),
  put: <T>(path: string, body?: unknown) =>
    apiRequest<T>(path, {
      method: "PUT",
      body: body !== undefined ? JSON.stringify(body) : undefined,
    }),
  delete: <T = void>(path: string) =>
    apiRequest<T>(path, { method: "DELETE" }),
  upload: <T>(path: string, formData: FormData) =>
    apiRequest<T>(path, { method: "POST", body: formData }),
};
