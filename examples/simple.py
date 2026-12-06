def run():
    n = int(input("n = "))
    total = 0
    k = 0
    while k < 5:
        total = total + k * n
        k = k + 1
    print("out =", total)
    return total


if __name__ == "__main__":
    run()
