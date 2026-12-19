---
title: TYPE (structures et énumérations)
category: declarations
keys: TYPE, END_TYPE, STRUCT, END_STRUCT
---
`TYPE` définit vos propres types de données : des énumérations avec des valeurs nommées et des structures qui regroupent plusieurs variables en une seule.

## Syntaxe

```
TYPE
    E_Nom : (Valeur1, Valeur2, Valeur3);
    ST_Nom : STRUCT
        Membre : Type;
    END_STRUCT;
END_TYPE
```

## Exemple

{{example TYPE}}

## Remarques

- Les membres d’une structure se lisent et s’écrivent avec un point : `Pump.Speed := 50.0;`.
- Les énumérations rendent les instructions [[CASE]] faciles à lire.
- Les définitions de types se placent avant les programmes qui les utilisent, ou dans un objet séparé.
- Une structure peut donner à chaque membre sa place, pour un télégramme ou un tampon de communication : `Head AT %B0 : INT;`. Une variable du type à une adresse d’octet a alors chaque membre à cette adresse plus la sienne (runtime Procerion ; dans VAR d’un PROGRAM ou dans VAR_GLOBAL). %W, %D et %L comptent 2, 4 et 8 octets, et un membre doit commencer à un multiple entier de sa taille.

  ```
  TYPE Telegram : STRUCT
      Head AT %B0 : INT;
      Ready AT %X2.1 : BOOL;
      Value AT %D1 : DINT;
  END_STRUCT; END_TYPE

  Rx AT %IB8 : Telegram;      (* Head %IW4, Ready %IX10.1, Value %ID3 *)
  ```
