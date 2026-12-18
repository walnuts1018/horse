# MCPのOAuth設定

MCPは読み取り専用です。`get_household_context`はOAuthのユーザーが現在所属している世帯のみを返します。HorseのログインCookie、手動発行トークン、リクエストで指定された世帯IDでは認証できません。

## 公開前の確認

`MCP_OAUTH_JWKS_URL`を設定しない場合、APIはMCPのルートを登録しません。公開する場合は、以下の条件を実際の認可サーバーとMCPクライアントで確認します。

- `PUBLIC_ORIGIN`はHorseの公開HTTPSオリジンとし、ゲートウェイは`/mcp`と`/.well-known/oauth-protected-resource/mcp`を同じAPIへ転送します。
- HorseのWebログインとMCPは同じ`OIDC_ISSUER_URL`を使用します。MCPはその発行元で検証した`sub`だけを、ログイン済みユーザーとして登録された既存の世帯メンバーと照合します。
- `MCP_OAUTH_JWKS_URL`には同じ発行元のHTTPS JWKSを指定します。接続のリダイレクトは許可されません。
- 認可サーバーは認可コードとPKCE S256をサポートし、クライアントを登録します。OAuthの認可リクエストとトークンリクエストに含まれる`resource`から、`https://<公開ホスト>/mcp`のみを`aud`に含むアクセストークンを発行します。
- アクセストークンは`RS256`で署名し、ヘッダーの`typ`を`at+jwt`とします。認可サーバーは`horse:read`を要求したクライアントに対して許可された場合にのみそのscopeを付与します。IDトークンと別用途のアクセストークンでは動作しません。

MCPの認証保護と認可サーバーの連携が確認できるまで、ゲートウェイでMCPのルートを公開しないでください。

## 署名鍵の更新

APIはJWKSを最大5分キャッシュします。認可サーバーは新しい鍵をJWKSで公開してから5分以上待って署名鍵を切り替え、旧鍵で発行した有効なアクセストークンが失効するまで旧公開鍵を残します。侵害などで鍵を緊急撤去する場合は、キャッシュの更新を待たずAPIを再起動します。

## Keycloakの設定

Keycloak 26.8.3の事前登録クライアントで、PKCE S256による認可コード交換とトークン更新を確認しています。不要なクライアント登録を受け付けないため、接続先が事前登録に対応している場合はCIMDやDCRを有効にする必要はありません。

- `resource-indicators:v1`を有効にします。MCPリソース用のクライアントに`resource_url`としてHorseの公開MCP URLを指定します。
- 接続するMCPクライアントには、そのMCPリソース用クライアントをアクセストークンの対象にするAudienceマッパーを付けます。コールバックは接続先が示すURIだけを登録し、PKCE S256を必須にします。
- MCPクライアントに`horse:read`を許可し、アクセストークンの`typ=at+jwt`を有効にします。Realmをインポートした場合は、`basic`スコープまたは`Subject (sub)`マッパーがアクセストークンに`sub`を入れることを確認します。Horse WebとMCPで異なる`sub`を発行するPairwiseマッパーは使用しません。
- 事前登録で認可コードを使ったときだけでなく、更新後のアクセストークンも`aud`がMCP URLだけであることを確認します。

既存のIdPを上流ログインとして使う場合は、HorseのWebとMCPの両方に同じKeycloak Realmの発行元を設定します。別の発行元の`sub`やメールアドレスで既存のユーザーを自動的に引き継がないでください。

## 接続クライアント

Horseはモデル名ではなく、MCPへ接続するアプリをOAuthクライアントとして扱います。同じ認可サーバーを使い、リダイレクトURI、許可scope、同意の取り消しはクライアントごとに分けます。

- [OpenCode](https://opencode.ai/docs/mcp-servers/#oauth)でMuseを使う場合は、OpenCodeの事前登録クライアントを使用します。Streamable HTTPを指定し、`oauth.client_id`と、登録と同じループバックの`oauth.redirect_uri`を設定します。公開クライアントにシークレットは設定しません。
- [Gemini CLI](https://geminicli.com/docs/tools/mcp-server/#oauth-support-for-remote-mcp-servers)も別の公開クライアントを事前登録します。`httpUrl`を使用し、`oauth.clientId`・`oauth.redirectUri`・`oauth.scopes`を設定します。[Antigravity](https://antigravity.google/docs/mcp/#oauth)は製品が指定する専用HTTPSコールバックを登録します。ローカル版とRemote Agentsのコールバックは区別します。
- [Gemini Web・モバイル](https://support.google.com/gemini/answer/17209137)は、Googleアカウントのカスタムアプリ対応状況を確認してから、CLIと別のクライアントを使います。日本で利用可能であることは前提にしません。
- [ChatGPT](https://developers.openai.com/plugins/build/auth)は実際の接続画面に表示されたコールバックを登録します。事前登録が利用できる場合はそれを優先します。CIMDが必要な場合は、発行元がChatGPTのクライアントメタデータとトークンエンドポイント認証方式を処理できることを検証します。他クライアントのために無認証のDCRを開けません。

設定例だけで接続可能とは判断せず、クライアントごとにアクセストークン発行・更新、MCPのツール一覧・実行、別用途のトークンの拒否まで確認します。

### 書き込みの公開条件

接続クライアントの種別を理由に世帯データへのアクセス権を広げません。書き込みの公開前に、OAuthで要求したscopeと、Horseで人間が選んだ世帯・操作権限の両方を検証します。許可は発行元・ユーザー・クライアント・世帯の組み合わせで管理し、Horseで取り消せるようにします。ユーザーが退会した世帯は、以前の許可が残っていても使えません。

読み取り、未確認データの書き込み、証憑の登録を別scopeとして扱います。AIクライアントに会計の確定、削除、精算の締め、メンバー管理は許可しません。
