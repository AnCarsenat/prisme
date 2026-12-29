// doomgeneric for Pr1sme: the game draws into pipes, not the screen.
//
// Copyright (C) 2026 the Pr1sme contributors
//
// This program is free software; you can redistribute it and/or
// modify it under the terms of the GNU General Public License
// as published by the Free Software Foundation; either version 2
// of the License, or (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// Pr1sme runs this program as a custom app (a bundle in /home/user/apps/doom, see
// payloads/linux-calc/apps/external): pr1sme owns the display and the keyboard, starts this
// program confined (Landlock) in the bundle's data folder, and speaks Pr1sme's external-app
// protocol, version 1, over two pipes:
//
//   standard output (this program -> pr1sme): messages, each an 8-byte header
//     'P' 'D' kind 0  length (32 bits, little-endian)
//   then `length` bytes:
//     kind 'P': the palette, 256 x (red, green, blue) = 768 bytes, sent when it changes;
//     kind 'F': a frame, 320 x 200 palette indexes, row by row = 64000 bytes.
//   After a frame this program waits for pr1sme's acknowledgement: it never runs ahead of
//   the screen, and while pr1sme does not read (the app left in the background, the screen
//   off) the game is paused; the time spent waiting does not count as game time.
//
//   standard input (pr1sme -> this program): 2-byte messages
//     1 key   a calculator key (HP's key number, 0-50) went down
//     2 key   it went up
//     3 0     the last frame is on screen (the acknowledgement)
//
// The keys are mapped to Doom's here (keymap below, documented in docs/GUIDE.md). Enter while
// Doom asks a yes-or-no question is its "yes" key.
//
// The game: the first *.wad (by name) in the current folder (the bundle's data folder, where the
// owner may put their own IWAD), else ../freedoom1.wad (the bundle's Freedoom), unless -iwad is
// given. Doom's own messages (printf) go to standard error, which pr1sme keeps for its log. The
// program opens no device: if pr1sme goes away the pipes close and the game ends.

#include <dirent.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <time.h>
#include <unistd.h>

#include "doomgeneric.h"
#include "doomkeys.h"
#include "i_system.h"
#include "i_video.h"
#include "m_controls.h"

#if !defined(CMAP256) || DOOMGENERIC_RESX != 320 || DOOMGENERIC_RESY != 200
#error "build with -DCMAP256 -DDOOMGENERIC_RESX=320 -DDOOMGENERIC_RESY=200"
#endif

#define MSG_KEY_DOWN 1
#define MSG_KEY_UP 2
#define MSG_FRAME_SHOWN 3

#define KEYQUEUE_SIZE 64

// Waiting for pr1sme longer than this means the game was paused (not on screen).
#define PAUSE_MS 200

static int frame_fd = -1;
static uint64_t start_ms;
static uint64_t paused_ms;

static unsigned char key_queue[KEYQUEUE_SIZE][2];
static unsigned int key_read, key_write;

extern boolean palette_changed;
// A question waiting for y or n ("are you sure you want to quit?"), in m_menu.c.
extern int messageToPrint;
extern boolean messageNeedsInput;

static uint64_t now_ms(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000 + (uint64_t)ts.tv_nsec / 1000000;
}

// pr1sme is gone (or broke the protocol): end at once. exit() would save the configuration;
// nothing is lost but the settings changed since the last save.
static void gone(void)
{
    _exit(0);
}

static void write_all(const void *data, size_t len)
{
    const unsigned char *p = data;
    while (len > 0) {
        ssize_t n = write(frame_fd, p, len);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            gone();
        p += n;
        len -= (size_t)n;
    }
}

static void send_message(char kind, const void *data, uint32_t len)
{
    unsigned char header[8] = {'P', 'D', (unsigned char)kind, 0, (unsigned char)len,
                               (unsigned char)(len >> 8), (unsigned char)(len >> 16),
                               (unsigned char)(len >> 24)};
    write_all(header, sizeof header);
    write_all(data, len);
}

// HP's key numbers (crates/hal/src/key.rs) and the Doom keys each one presses.
enum {
    HP_UP = 2, HP_HELP = 3, HP_ESC = 4, HP_PLOT = 6, HP_LEFT = 7, HP_RIGHT = 8, HP_DOWN = 12,
    HP_BACKSPACE = 19, HP_PAREN = 28, HP_COMMA = 29, HP_ENTER = 30, HP_D7 = 32, HP_D8 = 33,
    HP_D9 = 34, HP_ALPHA = 36, HP_D4 = 37, HP_D5 = 38, HP_D6 = 39, HP_D1 = 42, HP_D2 = 43,
    HP_D3 = 44, HP_MINUS = 45, HP_D0 = 47, HP_SPACE = 49, HP_PLUS = 50,
};

static void queue_key(int pressed, unsigned char key);

static void calculator_key(int pressed, unsigned char hp)
{
    switch (hp) {
    case HP_UP: queue_key(pressed, KEY_UPARROW); break;
    case HP_DOWN: queue_key(pressed, KEY_DOWNARROW); break;
    case HP_LEFT: queue_key(pressed, KEY_LEFTARROW); break;
    case HP_RIGHT: queue_key(pressed, KEY_RIGHTARROW); break;
    // Enter: fire in the game, choose in the menus.
    case HP_ENTER: queue_key(pressed, KEY_ENTER); queue_key(pressed, KEY_FIRE); break;
    case HP_SPACE: queue_key(pressed, KEY_USE); break;
    case HP_ALPHA: queue_key(pressed, KEY_RSHIFT); break; // held: run
    case HP_PAREN: queue_key(pressed, KEY_STRAFE_L); break;
    case HP_COMMA: queue_key(pressed, KEY_STRAFE_R); break;
    case HP_ESC: queue_key(pressed, KEY_ESCAPE); break;
    case HP_BACKSPACE: queue_key(pressed, KEY_BACKSPACE); break;
    case HP_PLOT: queue_key(pressed, KEY_TAB); break; // the map
    case HP_HELP: queue_key(pressed, KEY_F1); break;
    case HP_MINUS: queue_key(pressed, KEY_MINUS); break;
    case HP_PLUS: queue_key(pressed, KEY_EQUALS); break;
    case HP_D1: queue_key(pressed, '1'); break;
    case HP_D2: queue_key(pressed, '2'); break;
    case HP_D3: queue_key(pressed, '3'); break;
    case HP_D4: queue_key(pressed, '4'); break;
    case HP_D5: queue_key(pressed, '5'); break;
    case HP_D6: queue_key(pressed, '6'); break;
    case HP_D7: queue_key(pressed, '7'); break;
    case HP_D8: queue_key(pressed, '8'); break;
    case HP_D9: queue_key(pressed, '9'); break;
    case HP_D0: queue_key(pressed, '0'); break;
    default: break;
    }
}

static void queue_key(int pressed, unsigned char key)
{
    if (key_write - key_read >= KEYQUEUE_SIZE)
        return; // full: drop
    key_queue[key_write % KEYQUEUE_SIZE][0] = (unsigned char)pressed;
    key_queue[key_write % KEYQUEUE_SIZE][1] = key;
    key_write++;
}

// Read pr1sme's messages until the frame is acknowledged; keys are queued for DG_GetKey.
static void wait_frame_shown(void)
{
    unsigned char msg[2];
    size_t have = 0;
    for (;;) {
        ssize_t n = read(STDIN_FILENO, msg + have, sizeof msg - have);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            gone();
        have += (size_t)n;
        if (have < sizeof msg)
            continue;
        have = 0;
        switch (msg[0]) {
        case MSG_KEY_DOWN:
            calculator_key(1, msg[1]);
            break;
        case MSG_KEY_UP:
            calculator_key(0, msg[1]);
            break;
        case MSG_FRAME_SHOWN:
            return;
        default:
            gone();
        }
    }
}

// I_Quit runs the exit functions (saving the configuration) and returns: end here, after them
// (registered first, so run last).
static void quit(void)
{
    fflush(stdout);
    exit(0);
}

void DG_Init(void)
{
    // Frames go to the real standard output; Doom's printf to standard error.
    frame_fd = dup(STDOUT_FILENO);
    if (frame_fd < 0 || dup2(STDERR_FILENO, STDOUT_FILENO) < 0) {
        fprintf(stderr, "pr1sme-doom: no output pipe\n");
        exit(1);
    }
    setvbuf(stdout, NULL, _IOLBF, 0);
    start_ms = now_ms();
    I_AtExit(quit, false);
}

void DG_DrawFrame(void)
{
    if (palette_changed) {
        unsigned char rgb[256 * 3];
        for (int i = 0; i < 256; i++) {
            rgb[3 * i] = colors[i].r;
            rgb[3 * i + 1] = colors[i].g;
            rgb[3 * i + 2] = colors[i].b;
        }
        send_message('P', rgb, sizeof rgb);
        palette_changed = false;
    }
    uint64_t t0 = now_ms();
    send_message('F', DG_ScreenBuffer, DOOMGENERIC_RESX * DOOMGENERIC_RESY);
    wait_frame_shown();
    uint64_t waited = now_ms() - t0;
    if (waited > PAUSE_MS)
        paused_ms += waited;
}

void DG_SleepMs(uint32_t ms)
{
    usleep(ms * 1000);
}

uint32_t DG_GetTicksMs(void)
{
    return (uint32_t)(now_ms() - start_ms - paused_ms);
}

int DG_GetKey(int *pressed, unsigned char *key)
{
    if (key_read == key_write)
        return 0;
    *pressed = key_queue[key_read % KEYQUEUE_SIZE][0];
    *key = key_queue[key_read % KEYQUEUE_SIZE][1];
    key_read++;
    // The calculator has no Y key: Enter answers yes to Doom's questions. Only while one is on
    // screen, so the Enter that chooses "Quit Game" does not also confirm it.
    if (*key == KEY_ENTER && messageToPrint && messageNeedsInput)
        *key = key_menu_confirm;
    return 1;
}

void DG_SetWindowTitle(const char *title)
{
    fprintf(stderr, "pr1sme-doom: %s\n", title);
}

static int has_wad_suffix(const char *name)
{
    size_t n = strlen(name);
    return n > 4 && strcasecmp(name + n - 4, ".wad") == 0;
}

// The owner's IWAD: the first *.wad by name in the current folder; NULL if none.
static char *own_wad(void)
{
    DIR *d = opendir(".");
    char *best = NULL;
    struct dirent *e;
    if (!d)
        return NULL;
    while ((e = readdir(d)) != NULL) {
        if (e->d_name[0] == '.' || !has_wad_suffix(e->d_name))
            continue;
        if (!best || strcmp(e->d_name, best) < 0) {
            free(best);
            best = strdup(e->d_name);
        }
    }
    closedir(d);
    return best;
}

int main(int argc, char **argv)
{
    int has_iwad = 0;
    for (int i = 1; i < argc; i++)
        if (strcmp(argv[i], "-iwad") == 0)
            has_iwad = 1;
    if (!has_iwad) {
        char *wad = own_wad();
        char **args = calloc((size_t)argc + 3, sizeof *args);
        if (!args)
            return 1;
        memcpy(args, argv, (size_t)argc * sizeof *args);
        args[argc] = "-iwad";
        args[argc + 1] = wad ? wad : "../freedoom1.wad";
        argc += 2;
        argv = args;
    }
    doomgeneric_Create(argc, argv);
    for (;;)
        doomgeneric_Tick();
    return 0;
}
