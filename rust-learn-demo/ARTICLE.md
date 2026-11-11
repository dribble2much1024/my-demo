# Rust OAuth2/OIDC 登录：Token、Session 与权限边界

> 来源：微信公众平台 · billchen
> 原文链接：https://mp.weixin.qq.com/s/mm9pWt5tmo-XBsDJT640Lg

---

所属：Rust 生产技术栈 / 身份认证 / Web 安全

“接入 OAuth 登录”常被写成四步：跳转到登录页，拿到 code，换 token，再把 token 放进 Cookie。
这四步跑通，只能说明 Provider 成功回调了应用。准备上线时，还得逐项回答下面这些问题：
• state 和 nonce 分别防什么，是否会被重放？

• PKCE 的 verifier 放在哪里，谁能看到它？

• ID Token 是给谁看的，Access Token 又是给谁用的？

• 浏览器 Cookie 里应该放 JWT，还是只放一个随机 Session ID？

• 用户有 admin 角色，是否等于当前请求可以访问所有管理 API？

• 注销时删除 Cookie 就够了吗？服务端的 Session 是否仍然有效？

• JWT 签名正确，但 iss、aud 或 exp 错了，为什么仍然必须拒绝？

这篇文章用一个小型登录闭环，把容易混在一起的几条边界拆开。完整流程如下：

```
浏览器
  │ GET /login
  ▼
应用生成 state + nonce + PKCE verifier（只存服务端）
  │ redirect
  ▼
OAuth Provider / OIDC Provider
  │ authorization code
  ▼
应用回调：一次性消费 state，携带 verifier 交换 Token
  │ 验证 ID Token 的签名、iss、aud、nonce、exp
  ▼
服务端创建 opaque Session，Cookie 只保存随机 Session ID
  │
  ▼
每个请求：Session -> 用户身份 -> 服务端权限判断
```

配套 Demo 内置了一个 Mock IdP，因此不需要外部账号。HMAC JWT 在这里仅用于模拟 OIDC 校验流程。到了生产环境，要换成 HTTPS、Provider discovery、JWKS 和经过审计的 OAuth/OIDC crate，Demo 里的开发密钥也不能继续使用。

### 一、先把 OAuth2 和 OIDC 分开
OAuth 2.0 管授权。它定义 authorization code、access token、scope 等协议角色，让客户端可以获得访问资源的许可，但不负责确认登录者的身份。
OIDC 在 OAuth 2.0 之上补了一层身份协议。Provider 返回 ID Token，应用据此确认用户的 sub、iss、aud、nonce 和有效期。
两种 Token 的职责不同：
Token
给谁消费
主要用途
是否适合直接当应用 Session
Access Token
Resource Server/API
调用受保护 API
通常不适合浏览器业务 Session
ID Token
OAuth Client
证明这次登录对应的身份
仅用于身份确认，不能当通用 API 访问令牌
Refresh Token
OAuth Client
获取新的 Access Token
必须按 Provider 和客户端类型严格保护
Session ID
应用自己的服务端
找到本地登录会话
可撤销、可轮换、可绑定本地状态

拿 ID Token 调业务 API，或者把 Access Token 的 scope 直接当成应用内部管理员权限，都会混淆协议边界。Provider 的身份声明需要先映射为本地用户，再由本地授权模型判断当前 API 能否执行。

### 二、Authorization Code + PKCE 的完整时序
公共客户端无法安全保存 client secret。有后端的 Web 应用也值得启用 PKCE，它能把回调里的 authorization code 绑定到最初发起登录的客户端实例。
每次发起登录，应用都要生成下面这些值：

```
state          防止攻击者把自己的回调结果注入受害者浏览器
nonce          把 ID Token 绑定到这次 OIDC 登录请求，防止旧 Token 重放
code_verifier  随机秘密，只保存在应用服务端
code_challenge BASE64URL(SHA256(code_verifier))，随授权请求发送
```

应用开始登录时生成随机值：

```
let state = random_token(32);
let verifier = random_token(32);
let nonce = random_token(32);
let challenge = pkce_challenge(&verifier);

oauth.pending.insert(
    state.clone(),
    PendingLogin {
        verifier,
        nonce,
        expires_at: now() + 300,
    },
);
```

接着把 state、nonce 和 code_challenge 放进授权 URL。verifier 留在服务端，不进入 URL、日志或浏览器可读的 Cookie。
回调里只有 code 还不够。应用先一次性消费 state，再把 code 和保存的 verifier 发送到 Provider 的 Token Endpoint。Provider 重新计算 challenge，匹配后才签发 Token。Demo 把双方放在同一进程里，用下面这段代码表达同一条协议约束：

```
let pending = oauth.pending.remove(state_token)
    .ok_or(AuthError::InvalidState)?;

if pending.expires_at remove 在验证成功前就消费 state 和 code，失败的回调也无法反复尝试同一组凭据。生产实现可以把失败原因记入审计日志，但可重放的 authorization code 不能写进日志。
state 负责绑定应用回调，防范 CSRF；nonce 负责绑定这次 OIDC 登录与 ID Token，防止旧 Token 重放。两者都要使用不可预测的随机字符串，用户 ID、时间戳和固定常量都不合格。

### 三、ID Token 必须验证整组 Claims
JWT 的三段格式是：

```
base64url(header) . base64url(payload) . base64url(signature)
```

拿到三段式 JWT，只完成了解码。要信任其中的 Claims，至少得做完下面这些校验：

```
1. 只允许配置的签名算法
2. 用 Provider JWKS 中对应的公钥验证签名
3. iss == 配置的 issuer
4. aud 包含当前 client_id
5. nonce == 本次登录保存的 nonce
6. exp 在当前时间之后，iat 不在未来太远
7. 按需要检查 azp、acr、amr 和 at_hash
```

Demo 为了单文件可运行，用 HMAC 模拟签名，并明确检查这些边界：

```
let claims: IdTokenClaims = decode_and_verify(token, key)?;

if claims.iss != issuer {
    return Err(AuthError::InvalidIdToken("issuer mismatch".into()));
}
if claims.aud != audience {
    return Err(AuthError::InvalidIdToken("audience mismatch".into()));
}
if claims.nonce != expected_nonce {
    return Err(AuthError::InvalidIdToken("nonce mismatch".into()));
}
if claims.exp 生产环境里，JWT 验证交给经过维护的 OAuth/OIDC 库。Rust 可以用 openidconnect 配合 reqwest，通过现成 API 处理 discovery、JWKS、算法和时间校验。库不会替应用决定信任谁，issuer 和 audience 仍要显式配置并逐项检查，Token 自己声明的任意 issuer 不能直接接受。

### 四、为什么浏览器 Cookie 只保存 Session ID
把完整 JWT 放进 Cookie，确实能少查一次数据库，随之而来的问题也很具体：

```
JWT 泄露前无法主动撤销
角色变更要等 Token 过期
Cookie 变大，容易撞上 Header 大小限制
把身份、权限和过期时间暴露给客户端
```

Demo 创建一个高熵 opaque Session：

```
let session_token = random_token(32);

sessions.insert(session_token.clone(), Session {
    subject: claims.sub,
    email: claims.email,
    permissions: permissions_for_roles(&claims.roles),
    expires_at: now() + 3600,
});
```

Cookie 本身只包含这个随机值：

```
let cookie = Cookie::build(("app_session", session_token))
    .path("/")
    .http_only(true)
    .same_site(SameSite::Lax)
    .secure(true)
    .build();
```

这些 Cookie 属性各自处理一类风险：
属性
作用
HttpOnly阻止页面 JavaScript 直接读取 Cookie，降低 XSS 窃取风险
Secure只在 HTTPS 连接发送；本地 HTTP Demo 可暂时关闭
SameSite=Lax限制跨站携带，兼容常见的顶层 OAuth 回调
Path=/明确 Cookie 的作用路径
Max-Age让浏览器侧过期时间与服务端 Session 生命周期接近

SameSite 只能收窄 CSRF 攻击面，覆盖不了所有场景。改变状态的请求仍要使用 CSRF Token 或 Origin/Referer 校验。业务若需要 SameSite=None，必须同时启用 Secure，并重新评估跨站攻击面。
服务端每次使用 Session 都要检查过期时间，并在过期时删除：

```
let session = sessions.get(&token).cloned()
    .ok_or(AuthError::InvalidSession)?;
if session.expires_at 部署后，这张表通常放在 Redis 或数据库中，至少记录 session_id_hash、user_id、创建时间、过期时间、最后访问时间、撤销时间和设备元数据。数据库只保存 Session ID 的哈希，发生只读泄露时，攻击者也无法直接拿记录中的值登录。

### 五、Session 固定与轮换
登录成功时必须生成新的 Session ID。继续沿用登录前的标识，攻击者就可能提前让受害者使用一个已知 Session ID，等受害者完成登录后再接管会话。这类攻击叫 Session Fixation。
安全的状态转换是：

```
匿名请求 -> 预登录 state/verifier
OAuth 回调成功 -> 创建全新的 Session ID
注销 -> 删除服务端 Session + 发送过期 Cookie
高风险操作后 -> 可选地再次轮换 Session ID
```

只删除浏览器 Cookie，服务端的旧 Session 依旧有效，复制过 Cookie 的攻击者还能继续使用。Demo 的 /logout 会同时删除服务端 Map 中的 Session，并发送一个 Max-Age=0 的 Cookie。分布式系统还要让所有应用实例共享撤销状态，不能由每个进程各自维护一张本地表。

### 六、Token 和 Session 的生命周期不必相同
登录回调拿到的 ID Token 可能只有 5 分钟有效，本地 Web Session 却可以持续 1 小时。两者服务于不同阶段：

```
Provider Token 生命周期：证明“这次登录刚刚由 Provider 完成”
本地 Session 生命周期：应用自己的登录策略和撤销策略
```

应用如果需要调用 Provider API，可以单独保存加密后的 Refresh Token，并把 Access Token 当作短生命周期缓存。Refresh Token 不进入浏览器可读存储，也不应因为“方便调试”被打印出来。
Session 续期要防止无限滑动：

```
absolute_expiry = 登录时间 + 24h
idle_expiry     = 最后访问时间 + 1h
有效期 = min(absolute_expiry, idle_expiry)
```

每次请求都刷新 last_seen_at 会让被盗 Cookie 永远有效。高风险系统还可以在 IP、设备指纹或认证强度变化时要求重新登录。

### 七、登录通过后，还要判断权限
认证确认“你是谁”，授权判断“你能做什么”。代码也要把这两个步骤分开：

```
let session = session_from_headers(&state, &headers).await?;

if !session.permissions.iter().any(|p| p == "admin:read") {
    return Err(AuthError::Forbidden);
}
```

Demo 只展示一个最小映射：

```
pub fn permissions_for_roles(roles: &[String]) -> Vec {
    let mut permissions = vec!["profile:read".to_string()];
    if roles.iter().any(|role| role == "admin") {
        permissions.push("admin:read".into());
    }
    permissions
}
```

实际项目还需要一套本地授权模型：

```
Provider subject -> local user
local user + tenant -> membership
membership + role -> permissions
resource -> tenant/owner/policy
```

如果只检查 admin 角色，多租户和对象级越权依然挡不住。多租户 API 要核对资源所属租户；对象级授权要确认当前用户是资源 owner，或持有该资源的显式权限。下面两个请求即使都带有 profile:read，授权结果也可能不同：

```
GET /tenants/acme/users/42
GET /tenants/other/users/42
```

处理第二个请求时，必须把路径中的 tenant 与 Session 的 membership 放在同一个授权判断里。路由层看到用户已经登录，无法证明他有权访问 other 租户。

### 八、浏览器不能决定角色
有些实现会直接接收浏览器传来的角色：

```
GET /admin
Cookie: session=...
X-Role: admin
```

另一种做法是把角色放进未签名的前端 localStorage，再由前端决定是否展示按钮。这些逻辑只能控制界面显示，服务端仍要独立完成权限校验。
服务端接受的角色和权限只能来自两个地方：

```
已验证的 Provider Claims
或应用自己的、服务端可控的授权数据库
```

即使 Provider 的 roles 已经签名，也要确认它来自正确的 issuer、正确的 client audience，并把它映射到应用认可的有限权限集合。不能把任意字符串角色直接拼成 SQL、路径或内部服务名。

### 九、认证错误怎么返回
对外响应要区分 401 和 403：

```
401 Unauthorized：没有有效 Session，需要重新登录
403 Forbidden：身份有效，但没有访问该资源的权限
```

“签名错了”“nonce 错了”“这个用户不存在”这类细节不应原样返回给不可信客户端。详细原因写入结构化审计日志，日志中的 code、Token、Cookie 和 verifier 则要脱敏：

```
tracing::warn!(error = %error, request_id = %request_id, "oauth callback rejected");
```

登录失败也要设置合理的速率限制。攻击者可以通过大量伪造 callback 消耗 Provider 请求、Session 存储或日志容量。

### 十、把状态机写成可测试的边界
身份代码的测试要盯住不变量。只测一条“登录成功”路径，覆盖不了攻击者会碰的边界：

```
#[test]
fn signed_id_token_checks_claim_boundaries() {
    let token = sign_claims(&claims(), b"development-key");
    assert!(validate_id_token(
        &token, b"development-key",
        "https://issuer.test", "client", "n", 1_500
    ).is_ok());
    assert!(validate_id_token(
        &token, b"development-key",
        "https://evil.test", "client", "n", 1_500
    ).is_err());
}
```

Demo 目前覆盖了四项：
1. PKCE challenge 是标准 BASE64URL 无填充编码的 SHA-256；

2. OAuth state 只能成功消费一次；

3. 角色只能映射为服务端定义的权限；

4. Session 过期后即使 Cookie 仍在，也返回 401。

还可以补上这些用例：
• 回调缺少 state、重复 code、过期 state；

• 错误签名、错误 alg、错误 iss、错误 aud、错误 nonce；

• Cookie 缺少 HttpOnly、Secure 或错误 SameSite；

• 普通用户访问管理 API 返回 403；

• 注销后旧 Session 不能再次访问；

• 两个并发请求同时轮换 Session 时旧 ID 的行为；

• 资源属于其他租户时必须拒绝。

单元测试一旦依赖真实 Provider，网络和外部配置就会让结果变得不稳定。Provider 的发现文档和 JWKS 可以由固定测试服务器提供给集成测试；claim 校验、Session 状态机和权限策略则使用固定输入，专门覆盖攻击边界。

### 十一、运行 Demo
进入源码目录：

```
cd workspaces/oauth2-oidc-demo
cargo run --offline
```

浏览器访问 http://127.0.0.1:3000/login，Mock IdP 会自动回调到 /oauth/callback。也可以用 curl 保存 Cookie：

```
curl -i -c cookies.txt -L http://127.0.0.1:3000/login
curl -b cookies.txt http://127.0.0.1:3000/me
curl -b cookies.txt http://127.0.0.1:3000/admin
curl -i -b cookies.txt -X POST http://127.0.0.1:3000/logout
```

检查代码：

```
cargo test --offline
cargo fmt --check
cargo clippy --offline --all-targets -- -D warnings
```

Demo 中的 HMAC JWT、内存 Session 和内置 Mock IdP 都是教学用的替身。生产环境至少要补齐下面这些组件：

```
HTTPS + 严格 redirect_uri
Provider discovery + JWKS 缓存与密钥轮换
经过审计的 OAuth/OIDC crate
Redis/数据库中的哈希 Session ID
CSRF/Origin 防护、速率限制、审计日志
多租户与对象级授权
Refresh Token 加密存储与轮换
```

### 十二、上线前检查
上线前按这张清单逐项核对：

```
[ ] authorization code 只在服务端交换，且启用 PKCE
[ ] state 一次性、短 TTL、不可预测
[ ] nonce 与本次 ID Token 绑定
[ ] 验证签名、alg、iss、aud、exp、iat
[ ] ID Token 不直接当业务 API Access Token
[ ] Cookie 只保存随机 Session ID，并设置 HttpOnly/Secure/SameSite
[ ] 登录成功后轮换 Session，注销时服务端撤销
[ ] Session 有 idle expiry 和 absolute expiry
[ ] 角色先映射本地权限，再做资源/租户授权
[ ] 401 与 403 语义清楚，错误细节不回显
[ ] Token、Cookie、verifier 和 authorization code 不进入日志
```

OAuth 登录最容易出问题的地方，是把不同凭据混在一起：ID Token 被拿去调用业务 API，Access Token 被当成本地权限，注销时只删 Cookie 却不撤销 Session。给每种凭据写清持有者、用途、有效期和撤销方式，再把 Token 校验、Session 管理、权限判断拆成独立模块，Rust 的类型和模块边界才能把这些约束落实到代码和测试里。
