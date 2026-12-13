---
name: repo
description: 使用 repo CLI 通过 .repo 清单把外部 git 仓库或子目录链接进项目。仓库里存在 .repo 文件，或需要新增、恢复依赖链接时使用。
---

# repo

`.repo` 是唯一需要提交的记录；checkout 和 symlink 都通过 `repo get` 重建。当前实现是 Rust 单文件 CLI。

## 常用命令

| 目的 | 命令 |
| --- | --- |
| 恢复当前目录所有引用 | `repo get` |
| 递归恢复 | `repo get -R` |
| 恢复指定清单 | `repo get path/to/x.repo` |
| 新增远程引用（默认共享缓存） | `repo get https://host/repo.git` |
| 检出到指定目录 | `repo get https://host/repo.git -l ./repo` |
| 指定清单路径 | `repo get https://host/repo.git -l ./repo -m ./custom.repo` |
| 多处引用同一 checkout | `repo get https://host/repo.git -s a/b/c -s d/e/f` |
| 固定分支/标签/提交 | `repo get https://host/repo.git@v1.2.0` |
| 只链接仓库子目录 | `repo get https://host/repo.git/sub/dir -s ./dir` |
| 查看帮助/版本 | `repo help` / `repo version` |

## 规则

- `repo get` 后第一个参数决定模式：`.repo` 结尾则重放清单，否则视为 remote。
- checkout 默认放共享缓存；`-l <path>` 是精确 checkout 目录，不要写 `-l .`，要写 `-l ./<repo>`。
- `-m <file.repo>` 必须带 `.repo`，允许带目录；默认 `./<repo>.repo`。
- `-s <path>` 可重复；Windows 上创建符号链接可能需要 Developer Mode 或管理员权限。
- `.repo` 必须含 `remote`；GitHub SSH 别名会规范化为 `git@github.com:owner/repo.git`。
- 每台机器通过 Git `insteadOf` 按 owner 路径选择 key；不要把机器专属别名写进 `.repo`。
- 若 checkout 目录已有 git 仓库，只有 remote 匹配时才能复用，否则失败。
- 需要更新 checkout 时加 `-u`，或让清单包含 `flags: update`。
- 路径相对 `.repo` 所在目录；只展开 `~`、`$VAR`、`${VAR}`。
- `-f` 会替换真实文件或目录，只在用户明确要求时使用。

## 安装

```sh
curl -fsSL https://raw.githubusercontent.com/contagxt/repo_cli/main/install.sh | sh
```

当前发布只覆盖 Linux x86_64，其他平台可源码构建。
