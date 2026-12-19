const apiErrorMessages: Record<string, string> = {
  BAD_USER_INPUT: "入力内容を確認してください",
  NOT_FOUND: "対象の記録が見つかりません。画面を更新してください",
  UNAUTHENTICATED: "ログインし直してから再送してください",
  FORBIDDEN: "操作する権限がありません。管理者に確認してください",
  CONFLICT: "記録が更新されました。最新の帳簿を確認してください",
  SERVER_ERROR: "一時的なサーバーエラーです。時間をおいて再送してください",
  INTERNAL: "一時的なサーバーエラーです。時間をおいて再送してください",
  INTERNAL_SERVER_ERROR: "一時的なサーバーエラーです。時間をおいて再送してください",
  SERVICE_UNAVAILABLE: "一時的なサーバーエラーです。時間をおいて再送してください",
  BAD_GATEWAY: "一時的なサーバーエラーです。時間をおいて再送してください",
  GATEWAY_TIMEOUT: "一時的なサーバーエラーです。時間をおいて再送してください",
};

export class ApiError extends Error {
  readonly code?: string;
  readonly status?: number;

  constructor(message: string, code?: string, status?: number) {
    const statusCode =
      code ??
      (status === 401
        ? "UNAUTHENTICATED"
        : status === 403
          ? "FORBIDDEN"
          : status === 404
            ? "NOT_FOUND"
            : status === 409
              ? "CONFLICT"
              : status !== undefined && status >= 500
                ? "SERVER_ERROR"
                : undefined);
    super((statusCode && apiErrorMessages[statusCode]) || message);
    this.code = statusCode;
    this.status = status;
  }
}

export class MutationUserError extends ApiError {
  constructor(message: string, code?: string, status?: number) {
    super(message, code, status);
    // 業務エラーの文言はサーバーが返した具体的な内容を優先し、コードごとの汎用文言で上書きしない。
    this.message = message;
  }
}
