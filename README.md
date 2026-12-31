# FusionETH

Usa duas internets ao mesmo tempo no Windows 11 (por exemplo, cabo e Wi-Fi de provedores ou contratos diferentes). Distribui as conexões entre as duas e, quando uma cai, passa tudo para a outra.

## Como funciona

- Um proxy HTTP local em `127.0.0.1:17890` recebe as conexões dos programas que respeitam o proxy do Windows (navegadores e a maioria dos aplicativos).
- Cada site novo vai para o link com menos carga, medida a cada 100 ms pelo tráfego total da placa e pelo aumento de latência.
- O mesmo site fica no mesmo link até passar 10 minutos sem uso, para não derrubar login de banco e afins com troca de IP. Enquanto um site baixa a 3 MB/s ou mais, as conexões novas dele vão para o link mais livre.
- Soma de velocidade: testes de velocidade (Speedtest, Fast), Steam e Windows Update alternam cada conexão entre os dois links desde a primeira.
- Modo jogo: com League of Legends ou CS2 aberto, sites novos e downloads novos vão para o outro link, e o link do jogo fica livre. Downloads que já estavam abertos não mudam de link.
- Placa desconectada: o Windows avisa e o link sai de uso na hora.
- Placa conectada, mas sem internet: após 150 ms sem resposta começa uma confirmação rápida; após 200 ms o link para de receber conexões novas; após 350 ms, as conexões presas nele são encerradas para o programa reconectar pelo outro.
- A sonda é uma consulta DNS pequena a cada 100 ms por link, alternando `1.1.1.1` e `8.8.8.8`. A confirmação abre uma conexão TCP a cada 25 ms, só enquanto há dúvida.
- Se a conexão não abre em 120 ms, o outro link é tentado em paralelo e o primeiro que responder vence.
- Endereços locais e rotas de VPN seguem a rota normal do Windows.
- Se o FusionETH parar, o script de proxy manda o Windows usar a conexão direta.

Não precisa de administrador, driver nem servidor externo.

## Limites

- A soma vale para várias conexões. Um download de conexão única usa um link só; dividir uma mesma conexão exige um servidor externo.
- Uma conexão aberta no link que caiu não sobrevive: o IP público muda. O programa precisa reconectar, o que navegadores fazem sozinhos. Manter a mesma conexão viva exige um túnel com servidor externo.
- Jogos, chamadas de voz/vídeo por UDP e programas que ignoram o proxy do Windows não passam por aqui.
- O nome dos sites é resolvido pelo DNS do Windows. Com um link fora, usa endereços consultados nos últimos 10 minutos ou pergunta também ao `1.1.1.1` pelo link bom.
- Somente IPv4.

## Uso

Baixe o `fusioneth.exe` na [última release](https://github.com/Isllanrx/FusionETH/releases/latest) ou compile.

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
