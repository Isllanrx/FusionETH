# Troca de link em milissegundos, inclusive em jogo

## Pedido original (2026-12-30)
Melhorar o FusionETH para que a troca entre cabo e Wi-Fi seja instantânea, em milissegundos, dinâmica, e funcione durante jogo em tempo real. Deve ser melhor que o Speedify.

## Prioridade máxima (usuário, 2026-12-30)
1. Troca rápida de um link para o outro, nos dois sentidos.
2. Balanceamento de carga em tempo real.

Todo o resto vem depois.

## Etapa 1: melhorar o FusionETH atual, sem servidor
Troca:
- Reagir ao aviso do Windows quando a placa cai (`NotifyIpInterfaceChange`), sem esperar a sonda de 500 ms. Meta: parar de usar o link em até 50 ms.
- Link conectado mas sem internet: sondas mais frequentes e detecção pelo próprio tráfego parado. Meta: até 300 ms, sem cortar conexão por falso alarme em link congestionado.
- Consultar o DNS pelos dois links em paralelo, preservando os nomes internos das VPNs.

Balanceamento:
- Medir o tráfego total de cada placa, incluindo jogos e programas fora do proxy.
- Escolher o link pela folga real: banda em uso, capacidade medida e aumento de latência. A latência também revela congestionamento causado por outros aparelhos da casa.
- Site com tráfego pesado e várias conexões pode usar os dois links; site leve mantém o mesmo link, para preservar login.

Limite: conexão já aberta não muda de link nesta etapa. Isso, e a troca sem queda em jogo, depende do túnel da etapa 2.

## Resultado da etapa 1 (v0.2.0, 2026-12-30)
Implementada e instalada. 17 testes passando.

Wi-Fi derrubado de verdade durante dois downloads nele, uma medição:
- Queda registrada em até 190 ms depois do comando de desligar, que sozinho levou cerca de 130 ms.
- Novas conexões HTTPS pelo cabo prontas em 0,21 a 0,45 s.
- Downloads que estavam no cabo não foram interrompidos.

A primeira versão travou uma conexão por 5 s após a queda. A causa provável é o DNS do Windows; a reserva de DNS foi corrigida e o travamento não se repetiu no teste seguinte.

Falta testar: cabo puxado, link conectado sem internet, link congestionado, VPN ligada e repetição das medições. A meta de até 50 ms após a queda não foi comprovada.

## Modo jogo e downloads, v0.5.0 (2026-12-30)
- Com `League of Legends.exe` ou `cs2.exe` aberto, tráfego novo sai do link do jogo. Testado com processo falso `cs2.exe` e 8 downloads: cabo em 0 MB/s, ping do servidor da CS2 em 17 ms, sem perda em 6 pacotes. Sem o modo: máximo de 20 ms e 1 perda em 6.
- Download fora da lista passou a somar os links: 43,6 + 22,2 MB/s.
- Falta testar com os jogos de verdade.

Latência medida para o túnel (conexão TCP, mediana, cabo / Wi-Fi):
- Oracle São Paulo: 27 / 21 ms. Oracle Vinhedo: 18 / 41 ms.
- Chat da Riot no Brasil: 19 / 20 ms. Servidor da partida de LoL: não medido.
- CS2 São Paulo: 17 ms por ping no cabo.
- Conclusão: o túnel é viável. Preferir São Paulo, com latência parecida nos dois links.

O túnel está parado até o usuário criar a conta na Oracle, com região de origem em São Paulo.

## Soma de velocidade, v0.4.0 (2026-12-30)
Pedido: unificar as duas redes de 300 Mbps em 600 no teste de velocidade, como o channel bonding do Speedify.
- Implementada a soma por conexão, sem servidor: conexões de volume alternam entre os links.
- Servidor da Ookla com 8 conexões: 272 Mbps no cabo, 376 no Wi-Fi, 637 com o FusionETH.
- No Chrome: Fast 670 Mbps; Speedtest 624,79 de download e 465,88 de upload.
- Falta o channel bonding por pacote, que soma uma única conexão. Depende do túnel da etapa 2. O servidor grátis de 50 Mbps não serve para isso; precisa de pelo menos 600 Mbps.
- Não testado: filme na Netflix, que usa os mesmos servidores do Fast.

## Resultado da v0.3.0 (2026-12-30)
Quatro quedas reais do Wi-Fi seguidas, com o cabo ligado:
- Queda registrada antes de o medidor externo notar a placa fora (precisão do medidor: dezenas de ms).
- Páginas novas logo após a queda: 56 a 104 ms, com nomes já consultados.
- Volta: Wi-Fi em uso 125 a 329 ms depois de a placa reconectar.
- 45 s com os dois links saturados, cerca de 84 MB/s somados: nenhuma queda falsa.

Placa conectada sem internet: limite programado de 350 ms, coberto só por teste unitário.

## Situação anterior (v0.1.0)
- Proxy HTTP local, só para conexões TCP de programas que respeitam o proxy do Windows. Jogos e chamadas por UDP não passam por ele.
- Wi-Fi derrubado durante um download: nova conexão pelo cabo em 1,2 s. A conexão antiga é cortada.
- Não testado: cabo puxado, link conectado mas sem internet, e uso junto com VPN.

## Restrição que define o projeto
Cada link tem um IP público próprio. Se o jogo sai direto por um link, trocar de link muda o IP e o servidor do jogo normalmente perde a sessão. Mudança só no PC não resolve de forma garantida. É preciso um servidor intermediário com IP fixo, que receba o tráfego pelos dois links.

## Arquitetura proposta (a validar)
1. Cliente no Windows com placa de rede virtual (candidato: Wintun), para capturar também UDP e jogos. Exige administrador.
2. Servidor próprio em Rust em um VPS perto do usuário e dos servidores dos jogos.
3. Túnel UDP cifrado e autenticado, com um caminho por link. Usar protocolo e biblioteca de criptografia consolidados, sem criar criptografia própria.
4. Tráfego de tempo real: cada pacote vai pelos dois links ao mesmo tempo. O servidor e o cliente entregam o primeiro que chega e descartam a cópia pelo número de sequência. Se um link cai, o outro já está entregando, sem esperar detecção.
5. Tráfego pesado: dividido entre os links conforme banda, latência e perda medidas continuamente.
6. Classificação dinâmica entre tempo real e pesado, com regra por programa.
7. Se o túnel ou o VPS falhar, voltar à conexão direta, preservando as rotas de VPN e da rede local.

## Critérios de aceite
- Partida e chamada em andamento continuam, com o mesmo IP público, ao derrubar qualquer um dos links.
- Meta inicial para tráfego de tempo real: interrupção de até 50 ms, medida por pacotes numerados a cada 5 ms. Repetir pelo menos 30 vezes por cenário e registrar mediana, p99 e pior caso.
- Cenários: cabo puxado, Wi-Fi desligado, link conectado sem internet, perda parcial e oscilação.
- Meta inicial de latência: até 5 ms acima da rota direta. Depende da localização do VPS.
- "Melhor que o Speedify" só é afirmado com teste lado a lado, no mesmo PC, links e cenários: interrupção, latência, variação, perda, banda somada e uso de CPU.

## Riscos e limites
- A duplicação gasta o dobro de dados no tráfego de tempo real.
- Se os dois links caírem juntos, não há troca possível. Os dois são da Giga+, então podem compartilhar infraestrutura.
- Alguns jogos restringem VPN ou IP de datacenter. Conferir a regra de cada jogo antes de testar.
- O VPS passa a ser ponto único de falha e limita a banda total.

## Decisões do usuário (2026-12-30)
- Prioridade: League of Legends e CS2, jogando de Vila Velha (ES). O usuário acha que os servidores ficam em São Paulo ou no Rio; confirmar medindo.
- Custo zero: não contratar VPS nem plano pago, nem usar recurso que possa gerar cobrança.

## Servidor sem custo (candidato: Oracle Cloud Always Free)
Conferido na documentação oficial em 2026-12-30:
- AMD Micro: 1/8 OCPU, 1 GB, até 50 Mbps para a internet. Deve bastar para jogo, não para somar os dois links.
- Ampere A1: total de 2 OCPUs e 12 GB; a banda acompanha as OCPUs.
- 10 TB de saída por mês. A máquina só pode ser criada na região de origem da conta.
- Pode faltar capacidade, e máquina ociosa por 7 dias pode ser recolhida.

Não confirmado: cartão no cadastro, região de São Paulo ou Vinhedo disponível para conta nova, latência a partir dos dois links e regras dos jogos para IP de datacenter.

O tráfego pesado fica no FusionETH atual, direto pelos links. O túnel atende só os jogos.

## Decisões pendentes
- O usuário criar a conta na Oracle, que pode pedir cartão para verificação.
- Autorizar a instalação da placa virtual, que exige administrador.

## Próximos passos (em ordem)
0. Fazer os testes que faltam da etapa 1. Os itens abaixo são a etapa 2 (túnel).
1. Medir pelos dois links a latência até os servidores de LoL e CS2 e até a região brasileira da Oracle. Verificar como cada jogo reage hoje à troca de link. Não exige conta.
2. Se a latência servir, o usuário cria a conta gratuita, com região de origem no Brasil.
3. Medir a linha de base: rota direta, FusionETH atual e Speedify.
4. Fazer o protótipo do túnel com duplicação entre um cliente e um servidor de teste, só com pacotes numerados, sem placa virtual. Continuar apenas se atingir a meta de interrupção.
5. Integrar a placa virtual, as rotas e o retorno à conexão direta.
6. Adicionar a divisão do tráfego pesado e a classificação dinâmica.
7. Testar com o jogo escolhido, comparar com o Speedify e atualizar README e `CLAUDE.md`.
