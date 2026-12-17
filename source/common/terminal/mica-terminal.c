// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// mica-terminal: opens the terminal of docs/keyboard.md §11, empty or
// running a command. The compositor starts it for Win+Enter, so that the
// lookup's directory reads stay out of its event loop.
//
//   mica-terminal                  an empty terminal
//   mica-terminal -- COMMAND...    the terminal running COMMAND
//   mica-terminal --print [-- ...] what it would run, one word per line,
//                                  after "source <n>" and "id <desktop ID>"

#include "terminal.h"

#include <stdio.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv)
{
    bool print = false;
    int first = argc;
    for (int i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--print") == 0) {
            print = true;
        } else if (strcmp(argv[i], "--") == 0) {
            first = i + 1;
            break;
        } else {
            fprintf(stderr, "Usage: mica-terminal [--print] [-- COMMAND...]\n");
            return 2;
        }
    }
    struct mica_terminal_env env;
    mica_terminal_env_get(&env);
    struct mica_terminal terminal;
    if (!mica_terminal_find(&env, &terminal)) {
        fprintf(stderr, "mica-terminal: no terminal is installed\n");
        return 1;
    }
    char **command = mica_terminal_argv(&terminal, (const char *const *)argv + first);
    if (print) {
        printf("source %d\nid %s\n", (int)terminal.source, terminal.id ? terminal.id : "");
        for (char **word = command; *word; ++word) {
            printf("%s\n", *word);
        }
        mica_terminal_strv_free(command);
        mica_terminal_free(&terminal);
        return 0;
    }
    execv(command[0], command);
    perror(command[0]);
    mica_terminal_strv_free(command);
    mica_terminal_free(&terminal);
    return 127;
}
