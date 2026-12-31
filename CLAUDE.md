# FusionETH

Proxy HTTP local em Rust, só para Windows, que balanceia conexões entre duas placas de rede e troca de link quando uma cai. Binário único, por usuário, sem administrador.

## Mapa

- `src/main.rs`: comandos `run`, `install`, `uninstall`
- `src/health.rs`: regra de link vivo ou morto
- `src/link.rs`: uma placa de rede, seus contadores e a abertura de conexão presa a ela
- `src/monitor.rs`: teste periódico dos links e corte das conexões do link morto
- `src/router.rs`: escolha do link, afinidade por site e tentativa paralela
- `src/request.rs`: leitura do pedido HTTP
- `src/proxy.rs` e `src/proxy.pac`: servidor, repasse de dados e script de proxy
- `src/setup.rs`: registro do Windows (proxy e início automático)
- `src/win.rs`: único arquivo com `unsafe`

## Comandos

- Lint: `cargo clippy --all-targets`
- Testes: `cargo nextest run`
- Build: `cargo build --release`

## Invariantes

- O servidor escuta só em `127.0.0.1`, porque aberto na rede viraria um proxy público.
- O script de proxy termina em `DIRECT`, porque sem isso a falha do programa deixa o usuário sem internet.
- Endereço local ou com rota por outra placa usa a rota do Windows, porque prender à placa física contornaria a VPN.
- Só corta conexões do link morto quando o outro está vivo, porque em queda geral o TCP ainda pode se recuperar.
- Logs não registram sites acessados.
- Código sem comentários e arquivos com até 400 linhas; explicações ficam em `.md`.

## Pronto significa

Lint e testes passando. Mudança em `monitor`, `router` ou `win`: também derrubar um link real durante um download e conferir `/status`.
