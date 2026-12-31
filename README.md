# FusionETH

Usa duas internets ao mesmo tempo no Windows 11 (por exemplo, cabo e Wi-Fi de provedores ou contratos diferentes). Distribui as conexões entre as duas e, quando uma cai, passa tudo para a outra.

## Como funciona

- Um proxy HTTP local em `127.0.0.1:17890` recebe as conexões dos programas que respeitam o proxy do Windows (navegadores e a maioria dos aplicativos).
- Cada site novo vai para o link com menos carga. O mesmo site fica no mesmo link por 10 minutos, para não derrubar login de banco e afins com troca de IP.
- Cada link é testado a cada 500 ms. Na primeira falha ele para de receber conexões novas; na segunda, as conexões presas nele são encerradas para o programa reconectar pelo outro.
- Se a conexão não abre em 250 ms, o outro link é tentado em paralelo e o primeiro que responder vence.
- Endereços locais e rotas de VPN seguem a rota normal do Windows.
- Se o FusionETH parar, o script de proxy manda o Windows usar a conexão direta.

Não precisa de administrador, driver nem servidor externo.

## Limites

- A soma vale para várias conexões. Um download de conexão única usa um link só, e um site com várias conexões também fica em um link.
- Uma conexão aberta no link que caiu não sobrevive: o IP público muda. O programa precisa reconectar, o que navegadores fazem sozinhos. Manter a mesma conexão viva exige um túnel com servidor externo.
- Jogos, chamadas de voz/vídeo por UDP e programas que ignoram o proxy do Windows não passam por aqui.
- O nome dos sites é resolvido pelo DNS do Windows.
- Somente IPv4.

## Uso

Compilar:

```powershell
cargo build --release
```

Ver o nome das placas:

```powershell
Get-NetAdapter | Where-Object Status -eq Up
```

Instalar para o usuário atual, com início automático no logon (use o caminho em que o `cargo` gerou o executável):

```powershell
.\target\release\fusioneth.exe install "Ethernet" "Wi-Fi"
```

Ver o estado dos links:

```powershell
Invoke-RestMethod http://127.0.0.1:17890/status
```

Remover e voltar ao normal:

```powershell
& "$env:LOCALAPPDATA\fusioneth\fusioneth.exe" uninstall
```

Os logs ficam em `%LOCALAPPDATA%\fusioneth\logs`, por 7 dias, e não registram os sites acessados.
