Usa duas internets ao mesmo tempo no Windows 11 e troca de link quando uma cai.

## Instalar

Baixe o `fusioneth.exe`, veja o nome das suas placas e instale com os nomes delas:

```powershell
Get-NetAdapter | Where-Object Status -eq Up
.\fusioneth.exe install "Ethernet" "Wi-Fi"
```

Ele roda escondido e inicia a cada logon. Estado dos links: http://127.0.0.1:17890/status

O executável não é assinado, então o Windows pode mostrar um aviso do SmartScreen. Confira o arquivo com o `fusioneth.exe.sha256`:

```powershell
(Get-FileHash .\fusioneth.exe).Hash
```

Limites e remoção: veja o [README](https://github.com/Isllanrx/FusionETH#readme).
