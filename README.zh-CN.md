# prompt-ferry

[English](README.md)

Prompt Ferry 是可自托管的 OpenAI 兼容网关，按路由将 AI 请求转发给上游服务商。

- 在浏览器中管理上游端点、路由和客户端密钥。
- 查看用量，按需配置模型价格。
- 使用已认证的[节点连接](docs/node-peering.md)打通多个站点。

## 用 Compose 全新安装

**已有实例？** 启动或升级服务前，请先阅读[迁移指南](MIGRATING.md)。

先检查仓库根目录。**如果已有 `.env`，请停止操作。** 否则新建该文件，并分别生成两个随机值：

```sh
cp -n .env.example .env
openssl rand -hex 32
openssl rand -base64 32
```

1. 将十六进制结果填入 `POSTGRES_PASSWORD`。Compose 用 `POSTGRES_USER`、`POSTGRES_PASSWORD` 和 `POSTGRES_DB` 拼接容器内的数据库地址。同步更新宿主机工具使用的 `PROMPT_FERRY__DATABASE_URL`，保留回环地址。
2. 将 Base64 结果填入 `PROMPT_FERRY__MASTER_SECRET`。主密钥须保密、固定并备份。保留数据库、Valkey 和网关的数据卷与配置卷，包括节点身份。
3. 单节点保留 `PROMPT_FERRY__PEERS=[]`。即使只有一个数据库节点，也需要启用 TimescaleDB 的 PostgreSQL 和共享 Valkey。Compose 已提供这两项服务；首次配置时留空 `PROMPT_FERRY__VALKEY_URL` 即使用 Compose 默认值。

```sh
docker compose up -d --wait
curl -fsS http://127.0.0.1:8787/healthz
```

## 登录并连接客户端

在本机打开 <http://127.0.0.1:8787>，用主密钥完成初始化，再用账号登录。配置上游端点和路由，为该路由创建托管客户端密钥，用作推理 API 的 Bearer 令牌。**切勿把主密钥当作客户端令牌发送。**

Compose 只在回环地址发布端口。开放远程访问前请启用 HTTPS，反向代理须保留原始 `Host` 和浏览器的 `Origin`，以便初始化时校验来源。如需个人 MCP OAuth，请将 `PROMPT_FERRY__MCP_OAUTH_REDIRECT_BASE` 设为对外使用的规范 HTTPS 源地址。

另见[安全与 TLS](SECURITY.md)和[开发与贡献](CONTRIBUTING.md)。
