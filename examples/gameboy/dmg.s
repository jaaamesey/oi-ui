; Shows what `src/dmg.rs` found out: how each state of the app looks, and where each button leads.
; A state is 128 bytes: which 18 rows of tiles it has, the same for while the caret is off, and what the 5 buttons lead to.
; Only tiles that differ from what's on screen are written, so a caret is a tile or two.
	.module dmg
	.area	_ROM (ABS)

; The banks where states and rows start, which `src/dmg.rs` puts there.
first_state	= 0x3FFC
first_row	= 0x3FFE

; What there is to talk to.
P1	= 0x00
IF	= 0x0F
LCDC	= 0x40
STAT	= 0x41
LY	= 0x44
LYC	= 0x45
BGP	= 0x47
IE	= 0xFF

; High memory.
held	= 0x80	; the buttons that were down last time
pressed	= 0x81	; those that went down since anyone looked
blink	= 0x82	; frames until the caret comes or goes
off	= 0x83	; whether it's off: 0 or 36
row	= 0x86
cell	= 0x87
again	= 0x88	; frames until a button that's held counts once more

; Memory. What's on screen: which tile in each place, and which rows they came from.
tiles	= 0xC000	; 360 of two bytes
rows	= 0xC300	; 18 of two bytes
want	= 0xC340	; the state there is, copied here
line	= 0xC3C0	; a row, copied here

	.org	0
	.db	0
	.org	0x40
	jp	vblank
	.org	0x48
; Half way down come the tiles past the first 256. Those have numbers of their own.
	push	af
	ld	a, #0x81
	ldh	(LCDC), a
	pop	af
	reti

	.org	0x100
	nop
	jp	start

	.org	0x150
start:	di
	ld	sp, #0xE000
	; The screen may only be turned off while it's between two pictures.
1$:	ldh	a, (LY)
	cp	#145
	jr	nz, 1$
	xor	a
	ldh	(LCDC), a
	ldh	(0x26), a
	ldh	(0x42), a
	ldh	(0x43), a
	; All tiles are white, and tile 0 of the ROM is too.
	ld	hl, #0x8000
2$:	xor	a
	ld	(hl+), a
	ld	a, h
	cp	#0x98
	jr	nz, 2$
	ld	hl, #0xC000
3$:	xor	a
	ld	(hl+), a
	ld	a, h
	cp	#0xC3
	jr	nz, 3$
	ld	b, #0xC0
4$:	ld	a, #0xFF
	ld	(hl+), a
	dec	b
	jr	nz, 4$
	; Each place on screen has a tile to itself, in order.
	ld	hl, #0x9800
	ld	de, #12
	ld	bc, #0x1200
5$:	ld	a, c
	ld	(hl+), a
	inc	c
	ld	a, l
	and	#0x1F
	cp	#20
	jr	nz, 5$
	add	hl, de
	dec	b
	jr	nz, 5$

	xor	a
	ldh	(held), a
	ldh	(pressed), a
	ldh	(off), a
	ldh	(IF), a
	ld	a, #0xE4
	ldh	(BGP), a
	ld	a, #72
	ldh	(LYC), a
	ld	a, #0x40
	ldh	(STAT), a
	ld	a, #3
	ldh	(IE), a
	ld	a, #0x91
	ldh	(LCDC), a

	; Where it was, if that was kept by this same ROM.
	ld	bc, #0
	ld	a, #0x0A
	ld	(0x0000), a
	ld	hl, #0xA000
	ld	de, #0x014E
	ld	a, (de)
	cp	(hl)
	jr	nz, go
	inc	hl
	inc	de
	ld	a, (de)
	cp	(hl)
	jr	nz, go
	inc	hl
	ld	a, (hl+)
	ld	c, a
	ld	b, (hl)

; Shows state `bc`.
go:	ei
	ld	hl, #0xA000
	ld	a, (0x014E)
	ld	(hl+), a
	ld	a, (0x014F)
	ld	(hl+), a
	ld	a, c
	ld	(hl+), a
	ld	(hl), b
	; 128 to a bank.
	ld	l, c
	ld	h, b
	xor	a
	add	hl, hl
	adc	a, #0
	ld	d, a
	ld	a, (first_state)
	add	a, h
	ld	(0x2000), a
	ld	a, (first_state + 1)
	adc	a, d
	ld	(0x3000), a
	ld	a, c
	and	#0x7F
	ld	l, #0
	srl	a
	rr	l
	add	a, #0x40
	ld	h, a
	ld	de, #want
	ld	b, #82
6$:	ld	a, (hl+)
	ld	(de), a
	inc	de
	dec	b
	jr	nz, 6$
	xor	a
	ldh	(off), a
show:	ld	a, #30
	ldh	(blink), a
	call	draw

wait:	halt
	nop
	ldh	a, (pressed)
	or	a
	jr	nz, press
	ldh	a, (blink)
	or	a
	jr	nz, wait
	ldh	a, (off)
	xor	#36
	ldh	(off), a
	jr	show

; Which of the buttons it was, the first there is: right, left, up, down, A, B, select, start.
press:	ld	b, a
	xor	a
	ldh	(pressed), a
	ld	hl, #leads
7$:	ld	a, (hl+)
	srl	b
	jr	nc, 7$
	cp	#0xFF
	jr	z, wait
	ld	hl, #want + 72
	add	a, l
	ld	l, a
	ld	a, (hl+)
	ld	c, a
	ld	b, (hl)
	jp	go
leads:	.db	2, 0, 0, 2, 4, 6, 0xFF, 8

; Brings the screen to what's wanted, from the top down.
draw:	xor	a
	ldh	(row), a
8$:	call	one
	ldh	a, (row)
	inc	a
	ldh	(row), a
	cp	#18
	jr	nz, 8$
	ret

one:	add	a, a
	ld	c, a
	ld	b, #0
	ld	hl, #rows
	add	hl, bc
	push	hl
	ld	hl, #want
	add	hl, bc
	ldh	a, (off)
	ld	c, a
	add	hl, bc
	ld	a, (hl+)
	ld	c, a
	ld	b, (hl)
	pop	hl
	ld	a, (hl)
	cp	c
	jr	nz, 9$
	inc	hl
	ld	a, (hl-)
	cp	b
	ret	z
9$:	ld	a, c
	ld	(hl+), a
	ld	(hl), b
	; 256 rows to a bank, of 64 bytes each.
	ld	a, (first_row)
	add	a, b
	ld	(0x2000), a
	ld	a, (first_row + 1)
	adc	a, #0
	ld	(0x3000), a
	ld	l, c
	ld	h, #0x01
	add	hl, hl
	add	hl, hl
	add	hl, hl
	add	hl, hl
	add	hl, hl
	add	hl, hl
	ld	de, #line
	ld	b, #40
10$:	ld	a, (hl+)
	ld	(de), a
	inc	e
	dec	b
	jr	nz, 10$

	; `hl` is what's on screen: 40 bytes for each row.
	ldh	a, (row)
	ld	l, a
	ld	h, #0
	add	hl, hl
	add	hl, hl
	add	hl, hl
	ld	d, h
	ld	e, l
	add	hl, hl
	add	hl, hl
	add	hl, de
	ld	de, #tiles
	add	hl, de
	ld	de, #line
	xor	a
	ldh	(cell), a
11$:	ld	a, (de)
	inc	e
	ld	c, a
	ld	a, (de)
	inc	e
	ld	b, a
	ld	a, (hl+)
	cp	c
	jr	nz, 12$
	ld	a, (hl)
	cp	b
	jr	z, 13$
12$:	ld	(hl), b
	dec	hl
	ld	(hl), c
	inc	hl
	push	hl
	push	de
	call	put
	pop	de
	pop	hl
13$:	inc	hl
	ldh	a, (cell)
	inc	a
	ldh	(cell), a
	cp	#20
	jr	nz, 11$
	ret

; Writes tile `bc` where `hl` in `tiles` says, which has just been set to it.
put:	; Each place there has two bytes, and 16 on screen.
	dec	hl
	ld	a, h
	sub	#>tiles
	ld	h, a
	add	hl, hl
	add	hl, hl
	add	hl, hl
	ld	a, h
	add	a, #0x80
	ld	h, a
	; 1024 to a bank, from the first after this one.
	ld	a, b
	srl	a
	srl	a
	inc	a
	ld	(0x2000), a
	xor	a
	ld	(0x3000), a
	ld	a, b
	and	#3
	ld	d, a
	ld	e, c
	ld	b, #4
14$:	sla	e
	rl	d
	dec	b
	jr	nz, 14$
	ld	a, d
	add	a, #0x40
	ld	d, a
	call	half
; Half a tile, while the screen isn't being read: between two pictures, or right after a line has been drawn.
half:	ld	c, #STAT
15$:	ldh	a, (LY)
	cp	#144
	jr	c, 16$
	cp	#152
	jr	c, 18$
16$:	ldh	a, (c)
	and	#3
	cp	#3
	jr	nz, 15$
17$:	ldh	a, (c)
	and	#3
	jr	nz, 17$
18$:	.rept 8
	ld	a, (de)
	ld	(hl+), a
	inc	e
	.endm
	ret

; Between two pictures: back to the first tiles, and a look at the buttons.
vblank:	push	af
	ld	a, #0x91
	ldh	(LCDC), a
	push	bc
	ld	a, #0x20
	ldh	(P1), a
	ldh	a, (P1)
	ldh	a, (P1)
	cpl
	and	#0x0F
	ld	b, a
	ld	a, #0x10
	ldh	(P1), a
	ldh	a, (P1)
	ldh	a, (P1)
	ldh	a, (P1)
	ldh	a, (P1)
	cpl
	and	#0x0F
	swap	a
	or	b
	ld	b, a
	ld	a, #0x30
	ldh	(P1), a
	ldh	a, (held)
	cpl
	and	b
	ld	c, a
	ld	a, b
	ldh	(held), a
	ld	a, c
	or	a
	jr	z, 19$
	ld	a, #24
	ldh	(again), a
	jr	20$
	; The arrows go on for as long as they're held.
19$:	ld	a, b
	and	#0x0F
	jr	z, 21$
	ld	c, a
	ldh	a, (again)
	dec	a
	ldh	(again), a
	jr	nz, 21$
	ld	a, #8
	ldh	(again), a
20$:	ldh	a, (pressed)
	or	c
	ldh	(pressed), a
21$:	ldh	a, (blink)
	or	a
	jr	z, 22$
	dec	a
	ldh	(blink), a
22$:	pop	bc
	pop	af
	reti

