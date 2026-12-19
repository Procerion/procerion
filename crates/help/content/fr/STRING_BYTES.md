---
title: Texte en octets (STRING_TO_ARRAY_OF_BYTE)
category: functions
keys: STRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_STRING, WSTRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_WSTRING
---
Une liaison série, un télégramme réseau ou un registre d'appareil contient des octets, pas du texte. Ces fonctions placent les caractères d'un texte dans un `ARRAY OF BYTE` et les relisent.

## Fonctions

- `STRING_TO_ARRAY_OF_BYTE(S)` : les caractères de S, un octet chacun, à partir du premier élément du tableau. Les éléments après le texte valent 0 ; les caractères qui ne tiennent pas sont omis.
- `ARRAY_OF_BYTE_TO_STRING(A)` : le texte de A, jusqu'au premier octet nul ou jusqu'à la fin du tableau.
- `WSTRING_TO_ARRAY_OF_BYTE(W)` et `ARRAY_OF_BYTE_TO_WSTRING(A)` : la même chose pour un `WSTRING`, deux octets par caractère, l'octet de poids faible en premier (UTF-16LE). Un caractère nul termine le texte, et un dernier octet isolé est omis.

## Exemple

{{example STRING_BYTES}}

## Remarques

- Le tableau peut avoir des bornes quelconques, par exemple `ARRAY [1..32] OF BYTE` ; le texte commence à sa borne inférieure.
- Quand le résultat va dans un `STRING` plus court, le début du texte est conservé.
- La CEI 61131-3:2025 a aussi `USTRING` (UTF-8), que le compilateur n'a pas encore.
- Ces fonctions sont fournies avec le Procerion Runtime (v0.33.0 ou plus récent) ; un build pour OpenPLC ne les a pas.
